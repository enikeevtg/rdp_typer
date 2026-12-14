import CryptoKit
import Foundation
import LocalAuthentication
import Security
import TyperKit

@MainActor
public final class MacCredentialAuthentication: CredentialAuthenticating {
    private var context: LAContext?

    public init() {}

    public func authenticate() async throws -> Bool {
        let context = LAContext()
        self.context = context
        defer { if self.context === context { self.context = nil } }
        do {
            return try await context.evaluatePolicy(
                .deviceOwnerAuthentication, localizedReason: "Открыть учётные данные RDP Typer"
            )
        } catch let error as LAError where [.userCancel, .systemCancel, .appCancel].contains(error.code) {
            return false
        }
    }

    public func cancel() {
        context?.invalidate()
        context = nil
    }
}

public struct CredentialKeychain {
    private let account: String

    public init(directory: URL) {
        account = directory.standardizedFileURL.resolvingSymlinksInPath().path
    }

    public func key(create: Bool) throws -> SymmetricKey {
        // Используем связку входа, доступную сборкам с локальной подписью.
        let item: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: "local.rdptyper.credentials",
            kSecAttrAccount as String: account,
        ]
        let context = LAContext()
        context.interactionNotAllowed = true
        var query = item
        query[kSecUseAuthenticationContext as String] = context
        query[kSecReturnData as String] = true
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecSuccess {
            guard let data = result as? Data, data.count == 32 else { throw Failure.invalidKey }
            return SymmetricKey(data: data)
        }
        guard status == errSecItemNotFound, create else { throw Failure.keychain(status) }
        let key = SymmetricKey(size: .bits256)
        var newItem = item
        newItem[kSecUseAuthenticationContext as String] = context
        newItem[kSecValueData as String] = key.withUnsafeBytes { Data($0) }
        let added = SecItemAdd(newItem as CFDictionary, nil)
        if added == errSecDuplicateItem { return try self.key(create: false) }
        guard added == errSecSuccess else { throw Failure.keychain(added) }
        return key
    }

    private enum Failure: Error {
        case invalidKey
        case keychain(OSStatus)
    }
}
