import Foundation
import CFNetwork

enum APIError: LocalizedError, Equatable {
    case invalidResponse
    case server(status: Int, message: String)
    case unauthorized
    case noSession
    case transport(String)
    case invalidDownload

    var errorDescription: String? {
        switch self {
        case .invalidResponse:
            "服务器返回了无法识别的响应。"
        case .server(_, let message):
            message
        case .unauthorized, .noSession:
            "登录已过期，请重新登录。"
        case .transport(let message):
            "网络请求失败：\(message)"
        case .invalidDownload:
            "下载文件无效或已被系统移除。"
        }
    }
}

/// 串行保护服务器地址、会话凭据和令牌刷新任务的网络客户端。
///
/// Actor 隔离保证多个并发请求遇到 401 时只执行一次 Refresh Token 轮换；大文件上传
/// 和下载交给 URLSession 的文件 API，JSON 请求才进入内存。
actor APIClient {
    private var address: ServerAddress
    private var credential: SessionCredential?
    private var refreshTask: Task<SessionCredential, Error>?
    private let keychain: any CredentialStoring
    private let session: URLSession
    private let encoder: JSONEncoder
    private let decoder: JSONDecoder

    init(
        address: ServerAddress,
        keychain: any CredentialStoring,
        session: URLSession? = nil
    ) {
        self.address = address
        self.keychain = keychain

        let configuration = URLSessionConfiguration.ephemeral
        // 桌面文件客户端需要在配置错误、代理残留或本地网络权限被拒绝时及时反馈。
        // 等待连接会绕过 30 秒 request timeout，使目录界面可能持续转圈近一小时。
        configuration.waitsForConnectivity = false
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.urlCache = nil
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        configuration.httpMaximumConnectionsPerHost = 6
        configuration.timeoutIntervalForRequest = 30
        configuration.timeoutIntervalForResource = 60 * 60
        self.session = session ?? URLSession(configuration: configuration)

        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        self.encoder = encoder

        self.decoder = Self.makeDecoder()
    }

    var currentAddress: ServerAddress { address }
    var currentCredential: SessionCredential? { credential }

    func configure(address newAddress: ServerAddress) {
        guard address != newAddress else { return }
        address = newAddress
        credential = nil
    }

    func restoreSession() throws -> SessionCredential? {
        let restored = try keychain.load(account: credentialAccount)
        credential = restored
        return restored
    }

    func requestRegistrationCode(email: String) async throws -> ChallengeResponse {
        try await sendJSON(
            method: "POST",
            path: "api/auth/register/code",
            body: EmailCodeRequest(email: email),
            authenticated: false
        )
    }

    func register(
        email: String,
        password: String,
        confirmPassword: String,
        fullName: String?,
        challengeId: UUID,
        verificationCode: String
    ) async throws -> SessionCredential {
        let response: AuthResponse = try await sendJSON(
            method: "POST",
            path: "api/auth/register",
            body: RegisterRequest(
                email: email,
                password: password,
                confirmPassword: confirmPassword,
                fullName: fullName,
                challengeId: challengeId,
                verificationCode: verificationCode
            ),
            authenticated: false
        )
        return try persist(response)
    }

    func beginLogin(email: String, password: String) async throws -> ChallengeResponse {
        try await sendJSON(
            method: "POST",
            path: "api/auth/login",
            body: LoginRequest(email: email, password: password),
            authenticated: false
        )
    }

    func verifyLogin(challengeId: UUID, verificationCode: String) async throws
        -> SessionCredential {
        let response: AuthResponse = try await sendJSON(
            method: "POST",
            path: "api/auth/login/verify",
            body: VerificationRequest(
                challengeId: challengeId,
                verificationCode: verificationCode
            ),
            authenticated: false
        )
        return try persist(response)
    }

    func requestPasswordResetCode(email: String) async throws -> ChallengeResponse {
        try await sendJSON(
            method: "POST",
            path: "api/auth/password/forgot",
            body: EmailCodeRequest(email: email),
            authenticated: false
        )
    }

    func resetPassword(
        challengeId: UUID,
        verificationCode: String,
        newPassword: String,
        confirmPassword: String
    ) async throws -> MessageResponse {
        try await sendJSON(
            method: "POST",
            path: "api/auth/password/reset",
            body: ResetPasswordRequest(
                challengeId: challengeId,
                verificationCode: verificationCode,
                newPassword: newPassword,
                confirmPassword: confirmPassword
            ),
            authenticated: false
        )
    }

    func requestEmailChange(
        newEmail: String,
        currentPassword: String
    ) async throws -> ChallengeResponse {
        try await sendJSON(
            method: "POST",
            path: "api/auth/email/change/code",
            body: RequestEmailChangeCode(
                newEmail: newEmail,
                currentPassword: currentPassword
            )
        )
    }

    func changeEmail(challengeId: UUID, verificationCode: String) async throws
        -> SessionCredential {
        let response: AuthResponse = try await sendJSON(
            method: "POST",
            path: "api/auth/email/change",
            body: VerificationRequest(
                challengeId: challengeId,
                verificationCode: verificationCode
            )
        )
        return try persist(response)
    }

    func logout() async {
        if let refreshToken = credential?.refreshToken {
            let _: MessageResponse? = try? await sendJSON(
                method: "POST",
                path: "api/auth/logout",
                body: RefreshRequest(refreshToken: refreshToken),
                authenticated: true
            )
        }
        clearLocalCredential()
    }

    func logoutAll() async throws {
        let _: MessageResponse = try await sendJSON(
            method: "POST",
            path: "api/auth/logout-all",
            body: EmptyBody(),
            authenticated: true
        )
        clearLocalCredential()
    }

    func deleteAccount(currentPassword: String) async throws -> MessageResponse {
        let response: MessageResponse = try await sendJSON(
            method: "DELETE",
            path: "api/auth/account",
            body: DeleteAccountRequest(currentPassword: currentPassword),
            requestTimeout: 60 * 60
        )
        clearLocalCredential()
        return response
    }

    func list(path: String) async throws -> FileListResponse {
        try await send(
            method: "GET",
            path: "api/files/list",
            queryItems: path.isEmpty ? [] : [URLQueryItem(name: "path", value: path)]
        )
    }

    func createDirectory(path: String) async throws -> MessageResponse {
        try await sendJSON(method: "POST", path: "api/files/mkdir", body: PathRequest(path: path))
    }

    func createFile(path: String) async throws -> MessageResponse {
        try await sendJSON(method: "POST", path: "api/files/new-file", body: PathRequest(path: path))
    }

    func move(source: String, destination: String, overwrite: Bool) async throws -> MessageResponse {
        try await sendJSON(
            method: "POST",
            path: "api/files/move",
            body: TransferRequest(source: source, dest: destination, overwrite: overwrite)
        )
    }

    func copy(source: String, destination: String, overwrite: Bool) async throws -> MessageResponse {
        try await sendJSON(
            method: "POST",
            path: "api/files/copy",
            body: TransferRequest(source: source, dest: destination, overwrite: overwrite)
        )
    }

    func delete(path: String, recursive: Bool) async throws -> MessageResponse {
        try await send(
            method: "DELETE",
            path: "api/files/delete",
            queryItems: [
                URLQueryItem(name: "path", value: path),
                URLQueryItem(name: "recursive", value: recursive ? "true" : "false")
            ]
        )
    }

    func readText(path: String) async throws -> TextContentResponse {
        try await send(
            method: "GET",
            path: "api/files/text",
            queryItems: [URLQueryItem(name: "path", value: path)]
        )
    }

    func saveText(path: String, content: String) async throws -> UploadResponse {
        try await sendJSON(
            method: "POST",
            path: "api/files/text",
            body: SaveTextRequest(path: path, content: content)
        )
    }

    func readBinaryChunk(
        path: String,
        offset: UInt64,
        length: Int = 4_096
    ) async throws -> BinaryChunkResponse {
        try await send(
            method: "GET",
            path: "api/files/binary",
            queryItems: [
                URLQueryItem(name: "path", value: path),
                URLQueryItem(name: "offset", value: String(offset)),
                URLQueryItem(name: "length", value: String(length))
            ]
        )
    }

    func saveBinaryChunk(
        _ chunk: BinaryChunkResponse,
        data: Data
    ) async throws -> BinaryChunkResponse {
        try await sendJSON(
            method: "POST",
            path: "api/files/binary",
            body: SaveBinaryChunkRequest(
                path: chunk.path,
                offset: chunk.offset,
                expectedSha256: chunk.sha256,
                dataBase64: data
            )
        )
    }

    func upload(
        localURL: URL,
        remotePath: String,
        overwrite: Bool,
        unzip: Bool,
        progress: @escaping @Sendable (TransferProgressSample) -> Void = { _ in }
    ) async throws -> UploadResponse {
        let endpoint = unzip ? "api/files/upload-zip" : "api/files/upload"
        var request = try await authenticatedRequest(
            method: unzip ? "POST" : "PUT",
            path: endpoint,
            queryItems: [
                URLQueryItem(name: "path", value: remotePath),
                URLQueryItem(name: "overwrite", value: overwrite ? "true" : "false")
            ]
        )
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        let (data, response): (Data, URLResponse)
        do {
            (data, response) = try await session.upload(
                for: request,
                fromFile: localURL,
                delegate: UploadProgressDelegate(callback: progress)
            )
        } catch {
            throw APIError.transport(Self.transportDescription(for: error))
        }
        if let http = response as? HTTPURLResponse, http.statusCode == 401 {
            try await refreshCredential()
            request = try await authenticatedRequest(
                method: unzip ? "POST" : "PUT",
                path: endpoint,
                queryItems: [
                    URLQueryItem(name: "path", value: remotePath),
                    URLQueryItem(name: "overwrite", value: overwrite ? "true" : "false")
                ]
            )
            request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
            let retry: (Data, URLResponse)
            do {
                retry = try await session.upload(
                    for: request,
                    fromFile: localURL,
                    delegate: UploadProgressDelegate(callback: progress)
                )
            } catch {
                throw APIError.transport(Self.transportDescription(for: error))
            }
            if unzip {
                let zip: UploadZipResponse = try decodeResponse(retry.0, response: retry.1)
                return UploadResponse(path: zip.path, size: zip.totalBytes)
            }
            return try decodeResponse(retry.0, response: retry.1)
        }
        if unzip {
            let zip: UploadZipResponse = try decodeResponse(data, response: response)
            return UploadResponse(path: zip.path, size: zip.totalBytes)
        }
        return try decodeResponse(data, response: response)
    }

    func download(
        remotePath: String,
        progress: @escaping @Sendable (TransferProgressSample) -> Void = { _ in }
    ) async throws -> (URL, URLResponse) {
        let ticket: DownloadTicketResponse = try await send(
            method: "POST",
            path: "api/files/download-ticket",
            queryItems: [URLQueryItem(name: "path", value: remotePath)]
        )
        let url = try address.endpoint(
            "api/files/download-by-ticket",
            queryItems: [URLQueryItem(name: "ticket", value: ticket.ticket)]
        )
        let directory = FileManager.default.temporaryDirectory
            .appending(component: "NasClientMacDownloads", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(
            at: directory,
            withIntermediateDirectories: true
        )
        // Keep the remote extension on the controlled temporary file. AVFoundation
        // uses both byte sniffing and the URL type hint; an extensionless MP4/MOV can
        // otherwise be reported as unplayable even though its codec is supported.
        let remoteExtension = URL(fileURLWithPath: remotePath).pathExtension
        var controlledURL = directory.appending(component: UUID().uuidString)
        let extensionIsSafe = !remoteExtension.isEmpty &&
            remoteExtension.utf8.count <= 16 &&
            remoteExtension.unicodeScalars.allSatisfy(CharacterSet.alphanumerics.contains)
        if extensionIsSafe {
            controlledURL.appendPathExtension(remoteExtension)
        }

        do {
            let result = try await DownloadProgressDelegate(callback: progress).download(
                from: url,
                configuration: session.configuration,
                to: controlledURL
            )
            try validateHTTPResponse(result.1, data: nil)
            return result
        } catch let error as APIError {
            try? FileManager.default.removeItem(at: controlledURL)
            throw error
        } catch {
            try? FileManager.default.removeItem(at: controlledURL)
            throw APIError.transport(Self.transportDescription(for: error))
        }
    }

    private var credentialAccount: String {
        address.url.absoluteString
    }

    private func persist(_ response: AuthResponse) throws -> SessionCredential {
        let value = SessionCredential(response: response)
        try keychain.save(value, account: credentialAccount)
        credential = value
        return value
    }

    private func clearLocalCredential() {
        try? keychain.delete(account: credentialAccount)
        credential = nil
    }

    private func refreshCredential() async throws {
        // 所有等待者共享同一个刷新任务，避免可旋转 Refresh Token 被并发使用而触发
        // 服务端的重放检测和“退出所有设备”防护。
        if let refreshTask {
            _ = try await refreshTask.value
            return
        }
        guard let refreshToken = credential?.refreshToken else {
            throw APIError.noSession
        }
        let task = Task { [weak self] in
            guard let self else { throw APIError.noSession }
            let response: AuthResponse = try await self.sendJSON(
                method: "POST",
                path: "api/auth/refresh",
                body: RefreshRequest(refreshToken: refreshToken),
                authenticated: false,
                allowsRefresh: false,
                unauthorizedIsSessionFailure: true
            )
            return try await self.persist(response)
        }
        refreshTask = task
        defer { refreshTask = nil }
        do {
            _ = try await task.value
        } catch APIError.unauthorized {
            clearLocalCredential()
            throw APIError.unauthorized
        } catch {
            throw error
        }
    }

    private func authenticatedRequest(
        method: String,
        path: String,
        queryItems: [URLQueryItem] = []
    ) async throws -> URLRequest {
        if let credential, credential.expiresAt <= Date().addingTimeInterval(30) {
            try await refreshCredential()
        }
        guard let accessToken = credential?.accessToken else {
            throw APIError.noSession
        }
        var request = URLRequest(url: try address.endpoint(path, queryItems: queryItems))
        request.httpMethod = method
        request.setValue("Bearer \(accessToken)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        return request
    }

    private func send<Response: Decodable & Sendable>(
        method: String,
        path: String,
        queryItems: [URLQueryItem] = [],
        allowsRefresh: Bool = true
    ) async throws -> Response {
        var request = try await authenticatedRequest(
            method: method,
            path: path,
            queryItems: queryItems
        )
        let first = try await data(for: request)
        if let http = first.1 as? HTTPURLResponse, http.statusCode == 401, allowsRefresh {
            try await refreshCredential()
            request = try await authenticatedRequest(
                method: method,
                path: path,
                queryItems: queryItems
            )
            let retry = try await data(for: request)
            return try decodeResponse(retry.0, response: retry.1)
        }
        return try decodeResponse(first.0, response: first.1)
    }

    private func sendJSON<Body: Encodable & Sendable, Response: Decodable & Sendable>(
        method: String,
        path: String,
        body: Body,
        authenticated: Bool = true,
        allowsRefresh: Bool = true,
        unauthorizedIsSessionFailure: Bool? = nil,
        requestTimeout: TimeInterval? = nil
    ) async throws -> Response {
        var request: URLRequest
        if authenticated {
            request = try await authenticatedRequest(method: method, path: path)
        } else {
            request = URLRequest(url: try address.endpoint(path))
            request.httpMethod = method
            request.setValue("application/json", forHTTPHeaderField: "Accept")
        }
        request.setValue("application/json; charset=utf-8", forHTTPHeaderField: "Content-Type")
        request.httpBody = try encoder.encode(body)
        if let requestTimeout { request.timeoutInterval = requestTimeout }

        let first = try await data(for: request)
        if authenticated,
           allowsRefresh,
           let http = first.1 as? HTTPURLResponse,
           http.statusCode == 401 {
            try await refreshCredential()
            request = try await authenticatedRequest(method: method, path: path)
            request.setValue("application/json; charset=utf-8", forHTTPHeaderField: "Content-Type")
            request.httpBody = try encoder.encode(body)
            if let requestTimeout { request.timeoutInterval = requestTimeout }
            let retry = try await data(for: request)
            return try decodeResponse(
                retry.0,
                response: retry.1,
                unauthorizedIsSessionFailure: true
            )
        }
        return try decodeResponse(
            first.0,
            response: first.1,
            unauthorizedIsSessionFailure: unauthorizedIsSessionFailure ?? authenticated
        )
    }

    private func data(for request: URLRequest) async throws -> (Data, URLResponse) {
        do {
            return try await session.data(for: request)
        } catch {
            throw APIError.transport(Self.transportDescription(for: error))
        }
    }

    private static func transportDescription(for error: Error) -> String {
        let value = error as NSError
        if value.domain == kCFErrorDomainCFNetwork as String {
            switch value.code {
            case Int(CFNetworkErrors.cfErrorHTTPProxyConnectionFailure.rawValue),
                 Int(CFNetworkErrors.cfErrorHTTPSProxyConnectionFailure.rawValue),
                 Int(CFNetworkErrors.cfErrorPACFileError.rawValue),
                 Int(CFNetworkErrors.cfStreamErrorHTTPSProxyFailureUnexpectedResponseToCONNECTMethod.rawValue):
                return "系统代理不可用。请启动代理服务，或在“系统设置 → 网络 → Wi-Fi → 详细信息 → 代理”中关闭代理。"
            default:
                break
            }
        }
        guard value.domain == NSURLErrorDomain else {
            return error.localizedDescription
        }
        switch value.code {
        case NSURLErrorTimedOut, NSURLErrorCannotConnectToHost, NSURLErrorNetworkConnectionLost:
            return "无法连接服务器。若服务器位于局域网，请在“系统设置 → 隐私与安全性 → 本地网络”中允许 NasClientMac。"
        case NSURLErrorSecureConnectionFailed,
             NSURLErrorServerCertificateHasBadDate,
             NSURLErrorServerCertificateUntrusted,
             NSURLErrorServerCertificateHasUnknownRoot,
             NSURLErrorServerCertificateNotYetValid,
             NSURLErrorClientCertificateRejected,
             NSURLErrorClientCertificateRequired:
            return "TLS 连接失败。请确认服务器地址与证书域名一致，并允许 NasClientMac 访问本地网络。"
        default:
            return error.localizedDescription
        }
    }

    private func decodeResponse<Response: Decodable>(
        _ data: Data,
        response: URLResponse,
        unauthorizedIsSessionFailure: Bool = true
    ) throws -> Response {
        try validateHTTPResponse(
            response,
            data: data,
            unauthorizedIsSessionFailure: unauthorizedIsSessionFailure
        )
        do {
            return try decoder.decode(Response.self, from: data)
        } catch {
            throw APIError.invalidResponse
        }
    }

    private func validateHTTPResponse(
        _ response: URLResponse,
        data: Data?,
        unauthorizedIsSessionFailure: Bool = true
    ) throws {
        guard let http = response as? HTTPURLResponse else {
            throw APIError.invalidResponse
        }
        guard (200...299).contains(http.statusCode) else {
            let message = data
                .flatMap { try? decoder.decode(ErrorResponse.self, from: $0).message }
                ?? HTTPURLResponse.localizedString(forStatusCode: http.statusCode)
            if http.statusCode == 401, unauthorizedIsSessionFailure {
                throw APIError.unauthorized
            }
            throw APIError.server(status: http.statusCode, message: message)
        }
    }

    private static func makeDecoder() -> JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .custom { decoder in
            let container = try decoder.singleValueContainer()
            let value = try container.decode(String.self)
            let fractional = ISO8601DateFormatter()
            fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            if let date = fractional.date(from: value) {
                return date
            }
            let standard = ISO8601DateFormatter()
            standard.formatOptions = [.withInternetDateTime]
            if let date = standard.date(from: value) {
                return date
            }
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Invalid ISO 8601 timestamp"
            )
        }
        return decoder
    }
}

private struct EmptyBody: Encodable, Sendable {}
