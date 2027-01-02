import Foundation
import Security

/// Keychain-backed token store for Chronista Hub (iOS & visionOS).
/// Stores OIDC tokens strictly on-device (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`)
/// and performs a one-time migration from legacy `tokens.json` if present.
final class KeychainTokenStore: AppleSecretStore, @unchecked Sendable {
    private let service: String
    private let account: String
    private let legacyTokensFileURL: URL?
    private let lock = NSLock()

    init(
        service: String = "tech.anycreative.hub.tokens",
        account: String = "oidc-tokens",
        legacyTokensFileURL: URL? = nil
    ) {
        self.service = service
        self.account = account
        self.legacyTokensFileURL = legacyTokensFileURL
    }

    private var baseQuery: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }

    private var migrationDoneQuery: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: "\(account).legacy-done",
        ]
    }

    private func isLegacyMigrationDoneLocked() throws -> Bool {
        var query = migrationDoneQuery
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        let status = SecItemCopyMatching(query as CFDictionary, nil)
        if status == errSecSuccess {
            return true
        }
        if status == errSecItemNotFound {
            return false
        }
        throw AppleFfiError.Storage(message: "keychain marker read failed: \(status)")
    }

    private func markLegacyMigrationDoneLocked() throws {
        let data = Data("1".utf8)
        var addQuery = migrationDoneQuery
        addQuery[kSecValueData as String] = data
        addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let status = SecItemAdd(addQuery as CFDictionary, nil)
        if status == errSecSuccess {
            return
        }
        if status == errSecDuplicateItem {
            let updateAttrs: [String: Any] = [
                kSecValueData as String: data,
                kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            ]
            let updateStatus = SecItemUpdate(
                migrationDoneQuery as CFDictionary,
                updateAttrs as CFDictionary
            )
            if updateStatus != errSecSuccess {
                throw AppleFfiError.Storage(message: "keychain marker update failed: \(updateStatus)")
            }
            return
        }
        throw AppleFfiError.Storage(message: "keychain marker save failed: \(status)")
    }

    private func removeLegacyFileLocked(throwOnFailure: Bool) throws {
        guard let legacyURL = legacyTokensFileURL,
              FileManager.default.fileExists(atPath: legacyURL.path) else {
            return
        }
        do {
            try FileManager.default.removeItem(at: legacyURL)
        } catch {
            if throwOnFailure {
                throw AppleFfiError.Storage(
                    message: "failed to remove legacy tokens.json: \(error.localizedDescription)"
                )
            }
            NSLog("[ChronistaHub] failed to remove legacy tokens.json: %@", String(describing: error))
        }
    }

    func loadTokensJson() throws -> String? {
        lock.lock()
        defer { lock.unlock() }

        var query = baseQuery
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne

        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecSuccess {
            guard let data = item as? Data,
                  let text = String(data: data, encoding: .utf8) else {
                throw AppleFfiError.Storage(message: "keychain token payload is not valid UTF-8")
            }
            try? removeLegacyFileLocked(throwOnFailure: false)
            return text
        }
        if status != errSecItemNotFound {
            throw AppleFfiError.Storage(message: "keychain load failed: \(status)")
        }

        // One-time migration from legacy plaintext tokens.json when Keychain is empty and migration has not completed/logged out.
        if try isLegacyMigrationDoneLocked() {
            try removeLegacyFileLocked(throwOnFailure: true)
            return nil
        }
        guard let legacyURL = legacyTokensFileURL,
              FileManager.default.fileExists(atPath: legacyURL.path) else {
            return nil
        }
        let legacyData: Data
        do {
            legacyData = try Data(contentsOf: legacyURL)
        } catch {
            throw AppleFfiError.Storage(
                message: "failed to read legacy tokens.json: \(error.localizedDescription)"
            )
        }
        guard let legacyText = String(data: legacyData, encoding: .utf8) else {
            throw AppleFfiError.Storage(message: "legacy tokens.json is not valid UTF-8")
        }
        try saveLocked(legacyData)
        try markLegacyMigrationDoneLocked()
        try removeLegacyFileLocked(throwOnFailure: false)
        return legacyText
    }

    func saveTokensJson(json: String) throws {
        lock.lock()
        defer { lock.unlock() }

        guard let data = json.data(using: .utf8) else {
            throw AppleFfiError.Storage(message: "token JSON is not valid UTF-8")
        }
        try saveLocked(data)
        try markLegacyMigrationDoneLocked()
        try removeLegacyFileLocked(throwOnFailure: false)
    }

    func clearTokens() throws {
        lock.lock()
        defer { lock.unlock() }

        if legacyTokensFileURL != nil {
            try markLegacyMigrationDoneLocked()
        }
        let status = SecItemDelete(baseQuery as CFDictionary)
        if status != errSecSuccess && status != errSecItemNotFound {
            throw AppleFfiError.Storage(message: "keychain delete failed: \(status)")
        }
        if legacyTokensFileURL != nil {
            try removeLegacyFileLocked(throwOnFailure: true)
        }
    }

    private func saveLocked(_ data: Data) throws {
        var addQuery = baseQuery
        addQuery[kSecValueData as String] = data
        addQuery[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly

        let addStatus = SecItemAdd(addQuery as CFDictionary, nil)
        if addStatus == errSecSuccess {
            return
        }
        if addStatus == errSecDuplicateItem {
            let updateAttrs: [String: Any] = [
                kSecValueData as String: data,
                kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            ]
            let updateStatus = SecItemUpdate(baseQuery as CFDictionary, updateAttrs as CFDictionary)
            if updateStatus != errSecSuccess {
                throw AppleFfiError.Storage(message: "keychain update failed: \(updateStatus)")
            }
            return
        }
        throw AppleFfiError.Storage(message: "keychain save failed: \(addStatus)")
    }
}

enum HubDataDirectoryProtection {
    /// Marks the app data directory as excluded from iCloud/device backups and protects files
    /// at rest until first unlock after device boot.
    static func protectDirectory(at url: URL) {
        let fm = FileManager.default
        do {
            try fm.createDirectory(at: url, withIntermediateDirectories: true)
            var mutableURL = url
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try mutableURL.setResourceValues(values)
            try fm.setAttributes(
                [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
                ofItemAtPath: url.path
            )
        } catch {
            NSLog("[ChronistaHub] failed to protect data directory: %@", String(describing: error))
        }
    }
}
