import CryptoKit
import Foundation

@MainActor
public final class CredentialStore {
    private struct Bucket: Codable {
        let session: CredentialSession
        let count: Int
        let ciphertext: Data
    }

    private struct Index: Codable {
        var buckets: [Bucket]
    }

    public enum Failure: Error {
        case invalidIndex
    }

    private let fileURL: URL
    private let keyProvider: (_ create: Bool) throws -> SymmetricKey
    private var buckets: [CredentialSession: Bucket] = [:]
    private var key: SymmetricKey?
    // Ошибка чтения блокирует запись, чтобы восстановление файла было возможно.
    private let readError: Error?

    public init(fileURL: URL, keyProvider: @escaping (_ create: Bool) throws -> SymmetricKey) {
        self.fileURL = fileURL
        self.keyProvider = keyProvider
        do {
            let index = try JSONFile.makeDecoder().decode(Index.self, from: Data(contentsOf: fileURL))
            for bucket in index.buckets {
                guard bucket.count > 0, buckets[bucket.session] == nil else { throw Failure.invalidIndex }
                buckets[bucket.session] = bucket
            }
            readError = nil
        } catch let error as CocoaError where error.code == .fileReadNoSuchFile {
            readError = nil
        } catch {
            buckets = [:]
            readError = error
        }
    }

    public var sessions: Set<CredentialSession> { Set(buckets.keys) }

    public func count(for session: CredentialSession) -> Int { buckets[session]?.count ?? 0 }

    public func unlock() throws {
        if let readError { throw readError }
        _ = try encryptionKey()
    }

    public func lock() { key = nil }

    public func records(for session: CredentialSession) throws -> [Credential] {
        if let readError { throw readError }
        guard let bucket = buckets[session] else { return [] }
        let box = try AES.GCM.SealedBox(combined: bucket.ciphertext)
        let payload = try AES.GCM.open(
            box, using: encryptionKey(), authenticating: associatedData(for: bucket.session, count: bucket.count)
        )
        let records = try JSONFile.makeDecoder().decode([Credential].self, from: payload)
        guard records.count == bucket.count else { throw Failure.invalidIndex }
        return try Credential.validated(records)
    }

    @discardableResult
    public func replace(_ records: [Credential], for session: CredentialSession) throws -> [Credential] {
        let records = try Credential.validated(records)
        guard !records.isEmpty else {
            try remove(session)
            return records
        }
        if let readError { throw readError }
        let payload = try JSONFile.makeEncoder().encode(records)
        let box = try AES.GCM.seal(
            payload, using: encryptionKey(), authenticating: associatedData(for: session, count: records.count)
        )
        guard let ciphertext = box.combined else { throw Failure.invalidIndex }
        var next = buckets
        next[session] = Bucket(session: session, count: records.count, ciphertext: ciphertext)
        try save(next)
        return records
    }

    public func remove(_ session: CredentialSession) throws {
        if let readError { throw readError }
        var next = buckets
        guard next.removeValue(forKey: session) != nil else { return }
        try save(next)
    }

    private func encryptionKey() throws -> SymmetricKey {
        if let key { return key }
        let key = try keyProvider(buckets.isEmpty)
        self.key = key
        return key
    }

    private func associatedData(for session: CredentialSession, count: Int) -> Data {
        var data = Data()
        for value in [session.clientBundleID, session.title, String(count)] {
            let bytes = value.utf8
            data.append(contentsOf: "\(bytes.count):".utf8)
            data.append(contentsOf: bytes)
        }
        return data
    }

    private func save(_ next: [CredentialSession: Bucket]) throws {
        let index = Index(buckets: next.values.sorted {
            ($0.session.clientBundleID, $0.session.title) < ($1.session.clientBundleID, $1.session.title)
        })
        let data = try JSONFile.makeEncoder().encode(index)
        try FileManager.default.createDirectory(at: fileURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: fileURL, options: .atomic)
        buckets = next
    }
}
