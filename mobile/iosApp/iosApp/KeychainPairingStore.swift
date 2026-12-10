import Foundation
import Security
import Shared

/// The pairing kept in the Keychain, on this device only: it opens a shell on the Mac,
/// so it is neither synced nor restored onto another phone.
final class KeychainPairingStore: PairingStore {
    private let item: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "dev.bento.mobile",
        kSecAttrAccount as String: "pairing",
    ]

    func load() -> Pairing? {
        var search = item
        search[kSecReturnData as String] = true
        search[kSecMatchLimit as String] = kSecMatchLimitOne
        var found: CFTypeRef?
        guard SecItemCopyMatching(search as CFDictionary, &found) == errSecSuccess,
              let data = found as? Data,
              let text = String(data: data, encoding: .utf8) else { return nil }
        return Pairing.Companion.shared.decode(text: text)
    }

    func save(pairing: Pairing) {
        clear()
        var kept = item
        kept[kSecValueData as String] = Data(pairing.encode().utf8)
        kept[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(kept as CFDictionary, nil)
    }

    func clear() {
        SecItemDelete(item as CFDictionary)
    }
}
