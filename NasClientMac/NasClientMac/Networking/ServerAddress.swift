import Foundation

enum ServerAddressError: LocalizedError, Equatable {
    case malformed
    case credentialsNotAllowed
    case queryOrFragmentNotAllowed
    case unsupportedScheme
    case insecureRemoteHost

    var errorDescription: String? {
        switch self {
        case .malformed:
            "服务器地址无效。请输入包含协议和端口的地址。"
        case .credentialsNotAllowed:
            "服务器地址不能包含用户名或密码。"
        case .queryOrFragmentNotAllowed:
            "服务器地址不能包含查询参数或片段。"
        case .unsupportedScheme:
            "仅支持 HTTP 或 HTTPS。"
        case .insecureRemoteHost:
            "远程服务器必须使用 HTTPS；HTTP 仅限本机或局域网。"
        }
    }
}

/// 经过安全规范化的 API 基地址。
///
/// 公网 HTTP 在构造阶段即被拒绝；APIClient 因而不会意外把 Bearer Token 或邮箱密码
/// 发送到明文公网连接。
struct ServerAddress: Hashable, Sendable {
    let url: URL
    let usesUnencryptedHTTP: Bool

    init(_ rawValue: String) throws {
        let trimmed = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard
            var components = URLComponents(string: trimmed),
            let scheme = components.scheme?.lowercased(),
            let host = components.host?.lowercased(),
            !host.isEmpty
        else {
            throw ServerAddressError.malformed
        }
        guard components.user == nil, components.password == nil else {
            throw ServerAddressError.credentialsNotAllowed
        }
        guard components.query == nil, components.fragment == nil else {
            throw ServerAddressError.queryOrFragmentNotAllowed
        }
        guard scheme == "https" || scheme == "http" else {
            throw ServerAddressError.unsupportedScheme
        }
        let pathComponents = components.path.split(separator: "/", omittingEmptySubsequences: true)
        guard !pathComponents.contains("."), !pathComponents.contains("..") else {
            throw ServerAddressError.malformed
        }
        if scheme == "http", !Self.isLocalHost(host) {
            throw ServerAddressError.insecureRemoteHost
        }

        components.scheme = scheme
        components.host = host
        let basePath = components.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        components.path = basePath.isEmpty ? "" : "/\(basePath)"
        guard let normalized = components.url else {
            throw ServerAddressError.malformed
        }
        url = normalized
        usesUnencryptedHTTP = scheme == "http"
    }

    var displayValue: String {
        url.absoluteString
    }

    func endpoint(_ path: String, queryItems: [URLQueryItem] = []) throws -> URL {
        guard var components = URLComponents(url: url, resolvingAgainstBaseURL: false) else {
            throw ServerAddressError.malformed
        }
        let basePath = components.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let endpointPath = path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        components.path = "/" + [basePath, endpointPath].filter { !$0.isEmpty }.joined(separator: "/")
        components.queryItems = queryItems.isEmpty ? nil : queryItems
        guard let result = components.url else {
            throw ServerAddressError.malformed
        }
        return result
    }

    static func isLocalHost(_ host: String) -> Bool {
        let normalized = host.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        if normalized == "localhost" || normalized == "::1" || normalized.hasSuffix(".local") {
            return true
        }
        if !normalized.contains(".") && !normalized.contains(":") {
            return true
        }
        if normalized.hasPrefix("fe80:") || normalized.hasPrefix("fc") || normalized.hasPrefix("fd") {
            return true
        }
        let octets = normalized.split(separator: ".", omittingEmptySubsequences: false)
        guard octets.count == 4, let first = Int(octets[0]), let second = Int(octets[1]),
              octets.allSatisfy({ Int($0).map { (0...255).contains($0) } == true })
        else {
            return false
        }
        return first == 10
            || first == 127
            || (first == 169 && second == 254)
            || (first == 172 && (16...31).contains(second))
            || (first == 192 && second == 168)
    }
}
