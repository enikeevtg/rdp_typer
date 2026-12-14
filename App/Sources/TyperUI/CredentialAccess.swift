import Foundation
import Observation
import TyperKit

struct CredentialChoice: Identifiable {
    let id: UUID
    let name: String
}

@MainActor
@Observable
public final class CredentialAccess {
    public private(set) var isUnlocked = false
    public private(set) var isAuthenticating = false
    private var attempt: UUID?
    private var pendingAuthentication: Set<CredentialAuthenticationEvent> = [.applicationOpen]
    private(set) var editor: CredentialEditor?

    @ObservationIgnored let store: CredentialStore
    @ObservationIgnored private let authenticator: CredentialAuthenticating

    public init(store: CredentialStore, authenticator: CredentialAuthenticating) {
        self.store = store
        self.authenticator = authenticator
    }

    func unlock(using settings: CredentialAuthenticationSettings) async throws -> Bool {
        let requiresPrompt = settings.requiresPrompt(for: pendingAuthentication)
        if isUnlocked && !requiresPrompt { return true }
        guard !isAuthenticating else { return false }
        let token = UUID()
        defer {
            if attempt == token {
                attempt = nil
                isAuthenticating = false
            }
        }
        if requiresPrompt {
            attempt = token
            isAuthenticating = true
            let accepted = try await authenticator.authenticate()
            guard attempt == token, accepted else { return false }
        }
        do {
            try store.unlock()
        } catch {
            throw Failure.storageUnavailable
        }
        if requiresPrompt {
            pendingAuthentication.removeAll()
        } else {
            pendingAuthentication.remove(.inactivity)
        }
        isUnlocked = true
        return true
    }

    func lock(after event: CredentialAuthenticationEvent) {
        pendingAuthentication.insert(event)
        isUnlocked = false
        attempt = nil
        isAuthenticating = false
        authenticator.cancel()
        store.lock()
        editor?.conceal()
    }

    func choices(for session: CredentialSession) throws -> [CredentialChoice] {
        try records(for: session).map { CredentialChoice(id: $0.id, name: $0.name) }
    }

    func records(for session: CredentialSession) throws -> [Credential] {
        guard isUnlocked else { throw Failure.locked }
        return try store.records(for: session)
    }

    func openEditor(for session: CredentialSession) throws -> CredentialEditor {
        guard isUnlocked else { throw Failure.locked }
        if let editor {
            guard editor.session == session else { throw Failure.editorInUse }
            return editor
        }
        let editor = CredentialEditor(session: session, records: try store.records(for: session))
        self.editor = editor
        return editor
    }

    func saveSelection(in editor: CredentialEditor) throws {
        guard isUnlocked, self.editor === editor else { throw Failure.locked }
        guard let records = editor.recordsWithSavedSelection() else { return }
        let saved = try store.replace(records, for: editor.session)
        editor.didSaveSelection(saved)
    }

    func remove(_ id: UUID, in editor: CredentialEditor) throws {
        guard isUnlocked, self.editor === editor else { throw Failure.locked }
        var records = editor.savedRecords
        if let index = records.firstIndex(where: { $0.id == id }) {
            records.remove(at: index)
            records = try store.replace(records, for: editor.session)
        }
        editor.didRemove(id, records: records)
    }

    func closeEditor() {
        editor = nil
    }

    enum Failure: Error {
        case locked, editorInUse, storageUnavailable
    }
}

@MainActor
@Observable
public final class CredentialEditor {
    public let session: CredentialSession
    private(set) var savedRecords: [Credential]
    private var newRecord: Credential?
    private var edits: [UUID: Credential] = [:]
    var showsLogin = false
    var showsPassword = false
    var selectedID: UUID? {
        didSet { if oldValue != selectedID { conceal() } }
    }

    init(session: CredentialSession, records: [Credential]) {
        self.session = session
        self.savedRecords = records
        self.selectedID = records.first?.id
    }

    var choices: [CredentialChoice] {
        let saved = savedRecords.map { CredentialChoice(id: $0.id, name: $0.name) }
        guard let newRecord else { return saved }
        return saved + [CredentialChoice(
            id: newRecord.id, name: newRecord.name.isEmpty ? "Новая запись" : newRecord.name
        )]
    }

    var isCreating: Bool {
        guard let newRecord else { return false }
        return selectedID == newRecord.id
    }

    var selectedRecord: Credential? {
        if isCreating { return newRecord }
        guard let selectedID else { return nil }
        return edits[selectedID] ?? savedRecords.first { $0.id == selectedID }
    }

    func startAdding() {
        let draft = newRecord ?? Credential()
        newRecord = draft
        selectedID = draft.id
    }

    func conceal() {
        showsLogin = false
        showsPassword = false
    }

    func updateSelection(_ updated: Credential) {
        guard selectedID == updated.id else { return }
        if isCreating {
            newRecord = updated
        } else {
            edits[updated.id] = updated
        }
    }

    func recordsWithSavedSelection() -> [Credential]? {
        guard let record = selectedRecord else { return nil }
        if isCreating { return savedRecords + [record] }
        return savedRecords.map { $0.id == record.id ? record : $0 }
    }

    func didSaveSelection(_ records: [Credential]) {
        guard let selectedID else { return }
        if isCreating { newRecord = nil }
        edits[selectedID] = nil
        savedRecords = records
        conceal()
    }

    func didRemove(_ id: UUID, records: [Credential]) {
        guard let index = choices.firstIndex(where: { $0.id == id }) else { return }
        if newRecord?.id == id { newRecord = nil }
        edits[id] = nil
        savedRecords = records
        guard selectedID == id else { return }
        let remaining = choices
        selectedID = remaining.isEmpty ? nil : remaining[min(index, remaining.count - 1)].id
    }
}
