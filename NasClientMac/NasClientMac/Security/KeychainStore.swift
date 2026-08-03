import Foundation
import Security

protocol CredentialStoring: Sendable {
    func save(_ credential: SessionCredential, account: String) throws
    func load(account: String) throws -> SessionCredential?
    func delete(account: String) throws
}

enum KeychainError: LocalizedError {
    case unexpectedStatus(OSStatus)
    case invalidData

    var errorDescription: String? {
        switch self {
        case .unexpectedStatus(let status):
            "无法访问系统钥匙串（错误 \(status)）。"
        case .invalidData:
            "钥匙串中的会话数据已损坏。"
        }
    }
}

/// 以服务器地址为账户键保存会话的 Keychain 适配器。
///
/// 使用 `WhenUnlockedThisDeviceOnly`：只有设备处于解锁状态时才能读取，同时凭据不会
/// 进入 iCloud Keychain、备份迁移或另一台设备。
struct KeychainStore: CredentialStoring {
    private let service: String

    init(service: String = "com.Lukas.NasClientMac.session") {
        self.service = service
    }

    func save(_ credential: SessionCredential, account: String) throws {
        let data = try JSONEncoder().encode(credential)
        let baseQuery: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account
        ]
        let attributes: [String: Any] = [
            kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        ]
        let status = SecItemUpdate(baseQuery as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound {
            var insert = baseQuery
            attributes.forEach { insert[$0.key] = $0.value }
            let insertStatus = SecItemAdd(insert as CFDictionary, nil)
            guard insertStatus == errSecSuccess else {
                throw KeychainError.unexpectedStatus(insertStatus)
            }
        } else if status != errSecSuccess {
            throw KeychainError.unexpectedStatus(status)
        }
    }

    func load(account: String) throws -> SessionCredential? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne
        ]
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess else {
            throw KeychainError.unexpectedStatus(status)
        }
        guard let data = result as? Data else {
            throw KeychainError.invalidData
        }
        do {
            return try JSONDecoder().decode(SessionCredential.self, from: data)
        } catch {
            throw KeychainError.invalidData
        }
    }

    func delete(account: String) throws {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account
        ]
        let status = SecItemDelete(query as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw KeychainError.unexpectedStatus(status)
        }
    }
}
