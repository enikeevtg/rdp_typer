// Окно глобальных настроек. Изменения применяются сразу, текстовые поля
// клиента — по завершении редактирования.

import AppKit
import SwiftUI
import TyperKit

public struct GlobalSettingsView: View {
    @Bindable private var model: AppModel
    @State private var draft: GlobalSettings
    @State private var clients: [EditableClient]
    @FocusState private var clientField: ClientTextField?

    public init(model: AppModel) {
        self.model = model
        _draft = State(initialValue: model.settings)
        _clients = State(initialValue: model.settings.clients.map(EditableClient.init))
    }

    /// Черновик с клиентами из редактора.
    private var edited: GlobalSettings {
        var settings = draft
        settings.clients = clients.map(\.result)
        return settings
    }

    private var hotKeysCollide: Bool {
        draft.hotKeys.typeClipboard == draft.hotKeys.typeClipboardSecret
    }

    private var hasInvalidClients: Bool {
        let bundleIDs = clients.map { $0.result.bundleID }
        return bundleIDs.contains("") || Set(bundleIDs).count != bundleIDs.count
    }

    public var body: some View {
        Form {
            if let issue = model.settingsStorageIssue {
                Section { errorText(issue) }
            }
            clientsSection
            Section("Настройки новой RDP-сессии") {
                ChatSettingsForm(settings: $draft.defaultChatSettings)
                Text("Для первой RDP-сессии клиента. Новые сессии наследуют настройки последней использованной сессии этого клиента.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            hotKeysSection
            typingSection
            historySection
            credentialAuthenticationSection
            Section {
                Toggle("Открывать при входе в систему", isOn: $draft.launchAtLogin)
                if let error = model.loginItemError {
                    errorText(error)
                }
            }
        }
        .formStyle(.grouped)
        .frame(minWidth: 560, idealWidth: 600, minHeight: 520, idealHeight: 680)
        .background(SettingsInitialFocus())
        .onChange(of: edited) { applyChanges(includingClients: clientField == nil) }
        .onChange(of: clientField) { previous, _ in
            if previous != nil { applyChanges(includingClients: true) }
        }
        .onSubmit { clientField = nil }
        .onDisappear { applyChanges(includingClients: true) }
    }

    private func applyChanges(includingClients: Bool) {
        var changes = edited
        if !includingClients || hasInvalidClients { changes.clients = model.settings.clients }
        if hotKeysCollide { changes.hotKeys = model.settings.hotKeys }
        if changes != model.settings { model.saveSettings(changes) }
    }

    private func errorText(_ text: String) -> some View {
        Label(text, systemImage: "exclamationmark.triangle.fill")
            .font(.caption)
            .foregroundStyle(.red)
    }

    // MARK: Клиенты

    private var clientsSection: some View {
        Section {
            if clients.isEmpty {
                Text("Добавьте RDP-клиент, чтобы увидеть его сессии.")
                    .foregroundStyle(.secondary)
            }
            ForEach($clients) { $client in
                ClientEditor(client: $client, focusedField: $clientField) {
                    clientField = nil
                    clients.removeAll { $0.id == client.id }
                }
            }
            Menu("Добавить из запущенных приложений") {
                let apps = runningApplications
                if apps.isEmpty {
                    Text("Нет подходящих приложений")
                }
                ForEach(apps, id: \.bundleID) { app in
                    Button(app.name) {
                        clientField = nil
                        clients.append(EditableClient(RDPClient(
                            bundleID: app.bundleID, name: app.name, serviceWindowTitles: [], hasKeyboardModes: false
                        )))
                    }
                }
            }
        } header: {
            Text("RDP-клиенты")
        } footer: {
            if hasInvalidClients {
                errorText("У каждого RDP-клиента должен быть свой Bundle ID.")
            }
            Text("В список RDP-сессий попадают окна подключений этих приложений. Укажите заголовки служебных окон, которые нужно пропускать.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    /// Обычные запущенные приложения, которых ещё нет в списке.
    private var runningApplications: [(bundleID: String, name: String)] {
        let own = Bundle.main.bundleIdentifier
        let known = Set(clients.map(\.bundleID))
        var seen = Set<String>()
        return NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular }
            .compactMap { app -> (bundleID: String, name: String)? in
                guard let id = app.bundleIdentifier, id != own, !known.contains(id), seen.insert(id).inserted
                else { return nil }
                return (id, app.localizedName ?? id)
            }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    // MARK: Сочетания

    private var hotKeysSection: some View {
        Section("Сочетания") {
            ForEach(HotKeyAction.allCases, id: \.self) { action in
                VStack(alignment: .leading, spacing: 4) {
                    LabeledContent(title(action)) {
                        HotKeyRecorder(hotKey: $draft.hotKeys[action]) { recording in
                            model.isRecordingHotKey = recording
                        }
                    }
                    if let error = model.hotKeyErrors[action] {
                        errorText(error)
                    }
                }
            }
            if hotKeysCollide { errorText("Сочетания совпадают") }
            Text("Набор начнётся, когда отпущены все клавиши сочетания.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private func title(_ action: HotKeyAction) -> String {
        switch action {
        case .typeClipboard: "Набрать буфер обмена"
        case .typeClipboardSecret: "То же без сохранения в историю"
        }
    }

    // MARK: Набор и история

    private var typingSection: some View {
        Section("Набор") {
            Toggle(isOn: $draft.switchKeyboardMode) {
                Text("Переключать режим Windows App")
                Text("Перед набором включать Unicode, после — вернуть Scancode.")
            }
            Stepper(value: $draft.confirmThreshold, in: 100...1_000_000, step: 500) {
                LabeledContent("Подтверждать текст длиннее", value: Texts.characters(draft.confirmThreshold))
            }
        }
    }

    private var historySection: some View {
        Section("История") {
            Stepper(value: $draft.historyLimit, in: 1...200) {
                LabeledContent("Хранить незакреплённых сообщений на сессию", value: Texts.number(draft.historyLimit))
            }
            Stepper(value: $draft.inactiveChatDays, in: 1...365) {
                LabeledContent(
                    "Удалять закрытые RDP-сессии через",
                    value: "\(draft.inactiveChatDays) \(Texts.plural(draft.inactiveChatDays, "день", "дня", "дней"))"
                )
            }
        }
    }

    private var credentialAuthenticationSection: some View {
        let mode = draft.credentialAuthentication.mode
        return Section {
            Toggle("После открытия приложения", isOn: $draft.credentialAuthentication.afterOpening)
                .disabled(mode != .events)
            Toggle("После входа в систему", isOn: $draft.credentialAuthentication.afterSystemUnlock)
                .disabled(mode != .events)
            Toggle(
                "После \(CredentialAuthenticationSettings.inactivityMinutes) минут без использования учётных данных",
                isOn: $draft.credentialAuthentication.afterInactivity
            )
            .disabled(mode != .events)
            Toggle("Всегда", isOn: authenticationOverride(.always))
                .disabled(mode == .never)
            Toggle("Никогда", isOn: authenticationOverride(.never))
                .disabled(mode == .always)
        } header: {
            Text("Запрос Touch ID или пароля macOS")
        } footer: {
            Text("Подтверждение запрашивается при нажатии на ключ в шапке чата.")
        }
        .toggleStyle(.switch)
    }

    private func authenticationOverride(_ mode: CredentialAuthenticationMode) -> Binding<Bool> {
        Binding(
            get: { draft.credentialAuthentication.mode == mode },
            set: { draft.credentialAuthentication.mode = $0 ? mode : .events }
        )
    }
}

enum ClientTextField: Hashable {
    case name(UUID), bundleID(UUID), windowTitles(UUID)
}

/// Клиент в редакторе: свой номер строки (bundle id правится) и текст
/// служебных заголовков как набран.
struct EditableClient: Identifiable {
    let id = UUID()
    var bundleID: String
    var name: String
    var titlesText: String
    var hasKeyboardModes: Bool

    init(_ client: RDPClient) {
        bundleID = client.bundleID
        name = client.name
        titlesText = client.serviceWindowTitles.joined(separator: ", ")
        hasKeyboardModes = client.hasKeyboardModes
    }

    var result: RDPClient {
        RDPClient(
            bundleID: bundleID.trimmingCharacters(in: .whitespaces),
            name: name.trimmingCharacters(in: .whitespaces),
            serviceWindowTitles: titlesText.split(separator: ",")
                .map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.isEmpty },
            hasKeyboardModes: hasKeyboardModes
        )
    }
}

struct ClientEditor: View {
    @Binding var client: EditableClient
    let focusedField: FocusState<ClientTextField?>.Binding
    let onDelete: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                TextField("Название", text: $client.name)
                    .font(.headline)
                    .focused(focusedField, equals: .name(client.id))
                Button(role: .destructive, action: onDelete) {
                    Image(systemName: "trash")
                }
                .buttonStyle(.borderless)
                .help("Удалить клиента")
            }
            TextField("Bundle ID", text: $client.bundleID)
                .font(.system(.body, design: .monospaced))
                .focused(focusedField, equals: .bundleID(client.id))
            TextField("Служебные окна, через запятую", text: $client.titlesText)
                .focused(focusedField, equals: .windowTitles(client.id))
            Toggle("Есть режимы клавиатуры (Unicode/Scancode)", isOn: $client.hasKeyboardModes)
        }
        .padding(.vertical, 4)
    }
}
