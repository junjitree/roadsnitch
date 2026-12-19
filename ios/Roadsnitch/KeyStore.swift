import Foundation
import Security

/// Small secrets in the Keychain, readable after the first unlock so a
/// locked phone in a pocket can still use them; they never leave this
/// device.
enum Keychain {
    private static func query(_ service: String, _ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }

    static func load(service: String, account: String) -> Data? {
        var q = query(service, account)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &result) == errSecSuccess else { return nil }
        return result as? Data
    }

    /// Replaces any value saved under this service and account. Returns the
    /// Keychain status.
    @discardableResult
    static func save(_ value: Data, service: String, account: String) -> OSStatus {
        delete(service: service, account: account)
        var q = query(service, account)
        q[kSecValueData as String] = value
        q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return SecItemAdd(q as CFDictionary, nil)
    }

    static func delete(service: String, account: String) {
        SecItemDelete(query(service, account) as CFDictionary)
    }
}

/// The 16-byte session key a dash issued at pairing, one per dash.
enum KeyStore {
    private static let service = "roadsnitch.dash-session-key"

    static func load(_ dash: UUID) -> Data? {
        Keychain.load(service: service, account: dash.uuidString)
    }

    @discardableResult
    static func save(_ key: Data, for dash: UUID) -> OSStatus {
        Keychain.save(key, service: service, account: dash.uuidString)
    }

    static func forget(_ dash: UUID) {
        Keychain.delete(service: service, account: dash.uuidString)
    }
}
