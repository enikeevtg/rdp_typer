import Foundation

/// Учётные данные следуют за заголовком, даже если открыто несколько одноимённых окон.
public struct CredentialSession: Codable, Hashable, Sendable {
    public let clientBundleID: String
    public let title: String

    public init(clientBundleID: String, title: String) {
        self.clientBundleID = clientBundleID
        self.title = title
    }

    public init(_ chat: Chat) {
        self.init(clientBundleID: chat.clientBundleID, title: chat.title)
    }
}

public enum CredentialTransition: String, Codable, CaseIterable, Sendable {
    case tab, enter, none

    fileprivate var step: TypingStep? {
        switch self {
        case .tab: .tab
        case .enter: .returnKey(shift: false)
        case .none: nil
        }
    }
}

public struct Credential: Codable, Hashable, Identifiable, Sendable {
    public var id = UUID()
    public var name = ""
    public var login = ""
    public var password = ""
    public var typesLogin = true
    public var afterLogin = CredentialTransition.tab
    public var afterPassword = CredentialTransition.tab
    public var recordsHistory = false

    public init() {}

    public var typingSteps: [TypingStep] {
        var steps = typesLogin ? login.map { TypingStep.text(String($0)) } : []
        if typesLogin, let step = afterLogin.step { steps.append(step) }
        steps.append(contentsOf: password.map { .text(String($0)) })
        if let step = afterPassword.step { steps.append(step) }
        steps.append(.returnKey(shift: false))
        return steps
    }

    public static func validated(_ records: [Credential]) throws -> [Credential] {
        var names: [String] = []
        return try records.map { record in
            var record = record
            record.name = record.name.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !record.name.isEmpty else { throw CredentialValidationError.missingName }
            guard !names.contains(where: { $0.caseInsensitiveCompare(record.name) == .orderedSame }) else {
                throw CredentialValidationError.duplicateName
            }
            guard !record.password.isEmpty else { throw CredentialValidationError.missingPassword(record.name) }
            guard !record.typesLogin || !record.login.isEmpty else {
                throw CredentialValidationError.missingLogin(record.name)
            }
            let values = record.typesLogin ? [record.login, record.password] : [record.password]
            guard values.allSatisfy({ value in
                !value.contains(where: \.isNewline) && !value.unicodeScalars.contains {
                    $0.value < 32 || (127...159).contains($0.value)
                }
            }) else { throw CredentialValidationError.controlCharacter(record.name) }
            names.append(record.name)
            return record
        }
    }
}

public enum CredentialValidationError: Error, Equatable {
    case missingName, duplicateName, missingPassword(String), missingLogin(String), controlCharacter(String)
}

public enum CredentialAuthenticationMode: String, Codable, Hashable, Sendable {
    case events, always, never
}

public enum CredentialAuthenticationEvent: Hashable, Sendable {
    case applicationOpen, systemUnlock, inactivity
}

public struct CredentialAuthenticationSettings: Codable, Hashable, Sendable {
    public static let inactivityMinutes = 15

    public var afterOpening = true
    public var afterSystemUnlock = true
    public var afterInactivity = false
    public var mode = CredentialAuthenticationMode.events

    public init() {}

    public func requiresPrompt(for events: Set<CredentialAuthenticationEvent>) -> Bool {
        switch mode {
        case .always: true
        case .never: false
        case .events:
            (afterOpening && events.contains(.applicationOpen))
                || (afterSystemUnlock && events.contains(.systemUnlock))
                || (afterInactivity && events.contains(.inactivity))
        }
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let defaults = Self()
        afterOpening = try container.decodeIfPresent(Bool.self, forKey: .afterOpening) ?? defaults.afterOpening
        afterSystemUnlock = try container.decodeIfPresent(Bool.self, forKey: .afterSystemUnlock)
            ?? defaults.afterSystemUnlock
        afterInactivity = try container.decodeIfPresent(Bool.self, forKey: .afterInactivity) ?? defaults.afterInactivity
        mode = try container.decodeIfPresent(CredentialAuthenticationMode.self, forKey: .mode) ?? defaults.mode
    }
}

@MainActor
public protocol CredentialAuthenticating: AnyObject {
    func authenticate() async throws -> Bool
    func cancel()
}
