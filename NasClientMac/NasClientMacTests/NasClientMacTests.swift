import Foundation
import Testing
@testable import NasClientMac

@Suite("下载文件安装")
struct DownloadedFileInstallerTests {
    @Test func installsNewFileWithoutCreatingSiblingStagingFile() throws {
        let fixture = try DownloadFixture()
        defer { fixture.cleanUp() }
        let source = try fixture.source(containing: Data("new".utf8))
        let destination = fixture.destination.appending(component: "video.bin")

        try DownloadedFileInstaller.install(from: source, at: destination)

        #expect(try Data(contentsOf: destination) == Data("new".utf8))
        #expect(try FileManager.default.contentsOfDirectory(atPath: fixture.destination.path)
            == ["video.bin"])
    }

    @Test func replacesExistingSelectedFileWithoutLeavingSiblingFiles() throws {
        let fixture = try DownloadFixture()
        defer { fixture.cleanUp() }
        let source = try fixture.source(containing: Data("replacement".utf8))
        let destination = fixture.destination.appending(component: "video.bin")
        try Data("old".utf8).write(to: destination)

        try DownloadedFileInstaller.install(from: source, at: destination)

        #expect(try Data(contentsOf: destination) == Data("replacement".utf8))
        #expect(try FileManager.default.contentsOfDirectory(atPath: fixture.destination.path)
            == ["video.bin"])
    }
}

private struct DownloadFixture {
    let root: URL
    let incoming: URL
    let destination: URL

    init() throws {
        root = FileManager.default.temporaryDirectory
            .appending(component: "NasClientMacTests-\(UUID().uuidString)")
        incoming = root.appending(component: "incoming", directoryHint: .isDirectory)
        destination = root.appending(component: "destination", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: incoming, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: destination, withIntermediateDirectories: true)
    }

    func source(containing data: Data) throws -> URL {
        let url = incoming.appending(component: UUID().uuidString)
        try data.write(to: url)
        return url
    }

    func cleanUp() {
        try? FileManager.default.removeItem(at: root)
    }
}

@Suite("传输速率与进度")
struct TransferProgressTests {
    @Test func reportsSmoothedCurrentAndAverageRate() {
        var estimator = TransferRateEstimator()

        let first = estimator.sample(bytes: 1_000_000, elapsedNanoseconds: 1_000_000_000)
        let second = estimator.sample(bytes: 3_000_000, elapsedNanoseconds: 2_000_000_000)

        #expect(first.currentBytesPerSecond == 1_000_000)
        #expect(first.averageBytesPerSecond == 1_000_000)
        #expect(second.currentBytesPerSecond == 1_300_000)
        #expect(second.averageBytesPerSecond == 1_500_000)
    }

    @Test func clampsProgressToValidRange() {
        let transfer = ActiveTransferProgress(
            id: UUID(),
            fileName: "video.mp4",
            remotePath: "video.mp4",
            direction: .download,
            bytesTransferred: 1_200,
            totalBytes: 1_000,
            currentBytesPerSecond: 100,
            averageBytesPerSecond: 90
        )

        #expect(transfer.fraction == 1)
    }

    @Test func downloadSessionDelegateReportsReceivedBytes() async throws {
        let root = FileManager.default.temporaryDirectory
            .appending(component: "NasClientMacProgressTests-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [ChunkedDownloadURLProtocol.self]
        let recorder = ProgressSampleRecorder()
        let delegate = DownloadProgressDelegate { sample in
            recorder.append(sample)
        }
        let destination = root.appending(component: "download.bin")

        let (downloadedURL, response) = try await delegate.download(
            from: try #require(URL(string: "https://download.test/file.bin")),
            configuration: configuration,
            to: destination
        )

        #expect((response as? HTTPURLResponse)?.statusCode == 200)
        #expect(downloadedURL == destination)
        #expect(try Data(contentsOf: downloadedURL) == ChunkedDownloadURLProtocol.payload)
        #expect(recorder.samples.contains { $0.bytesTransferred > 0 })
        #expect(recorder.samples.last?.bytesTransferred == Int64(ChunkedDownloadURLProtocol.payload.count))
    }
}

private final class ProgressSampleRecorder: @unchecked Sendable {
    private let lock = NSLock()
    private var storage: [TransferProgressSample] = []

    var samples: [TransferProgressSample] { lock.withLock { storage } }

    func append(_ sample: TransferProgressSample) {
        lock.withLock { storage.append(sample) }
    }
}

private final class ChunkedDownloadURLProtocol: URLProtocol, @unchecked Sendable {
    static let payload = Data(repeating: 0xA5, count: 192 * 1_024)

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let url = request.url,
              let response = HTTPURLResponse(
                  url: url,
                  statusCode: 200,
                  httpVersion: "HTTP/1.1",
                  headerFields: ["Content-Length": String(Self.payload.count)]
              ) else {
            client?.urlProtocol(self, didFailWithError: APIError.invalidResponse)
            return
        }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)

        let chunkSize = Self.payload.count / 3
        for index in 0..<3 {
            let lowerBound = index * chunkSize
            let upperBound = index == 2 ? Self.payload.count : lowerBound + chunkSize
            client?.urlProtocol(self, didLoad: Self.payload.subdata(in: lowerBound..<upperBound))
            if index < 2 {
                Thread.sleep(forTimeInterval: 0.22)
            }
        }
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

@Suite("服务器地址安全策略")
struct ServerAddressTests {
    @Test(
        "允许本地 HTTP",
        arguments: [
            "http://127.0.0.1:6182",
            "http://localhost:6182",
            "http://192.168.1.20:6182",
            "http://10.0.0.2",
            "http://172.31.255.254",
            "http://nas.local:6182",
            "http://nasbox:6182",
            "http://[::1]:6182",
            "http://[fd12::1]:6182"
        ]
    )
    func allowsLocalHTTP(value: String) throws {
        let address = try ServerAddress(value)
        #expect(address.usesUnencryptedHTTP)
    }

    @Test(
        "拒绝公网 HTTP",
        arguments: [
            "http://example.com",
            "http://8.8.8.8",
            "http://172.32.0.1",
            "http://[2001:4860:4860::8888]"
        ]
    )
    func rejectsPublicHTTP(value: String) {
        #expect(throws: ServerAddressError.insecureRemoteHost) {
            try ServerAddress(value)
        }
    }

    @Test func allowsPublicHTTPSAndPreservesBasePath() throws {
        let address = try ServerAddress("HTTPS://nas.example.com/base/")
        let endpoint = try address.endpoint(
            "/api/files/list",
            queryItems: [URLQueryItem(name: "path", value: "文档/a b")]
        )
        #expect(endpoint.scheme == "https")
        #expect(endpoint.path == "/base/api/files/list")
        #expect(URLComponents(url: endpoint, resolvingAgainstBaseURL: false)?
            .queryItems?.first?.value == "文档/a b")
    }

    @Test func rejectsEmbeddedCredentialsAndFragments() {
        #expect(throws: ServerAddressError.credentialsNotAllowed) {
            try ServerAddress("https://user:password@example.com")
        }
        #expect(throws: ServerAddressError.queryOrFragmentNotAllowed) {
            try ServerAddress("https://example.com/#token")
        }
    }
}

@Suite("远程路径")
struct RemotePathTests {
    @Test(
        "拒绝危险名称",
        arguments: [
            "", ".", "..", "../secret", "a/b", #"a\b"#, "a\u{0000}b",
            "report.", "NUL.txt", "bad:name"
        ]
    )
    func rejectsUnsafeNames(value: String) {
        #expect(throws: (any Error).self) {
            try RemotePath.validatedName(value)
        }
    }

    @Test func joinsAndNavigatesWithoutNormalizingUserInput() throws {
        #expect(try RemotePath.validatedName(" 报告 2026.txt ") == "报告 2026.txt")
        #expect(RemotePath.join("工作/七月", "报告.txt") == "工作/七月/报告.txt")
        #expect(RemotePath.parent(of: "工作/七月/报告.txt") == "工作/七月")
        #expect(RemotePath.parent(of: "报告.txt").isEmpty)
        #expect(
            try RemotePath.validatedRelativePath(" 工作/七月/报告.txt ")
                == "工作/七月/报告.txt"
        )
    }
}

@Suite("文件类型判断")
struct FileTypeTests {
    @Test func classifiesKnownTypesConservatively() {
        let date = Date(timeIntervalSince1970: 0)
        let text = RemoteFileEntry(
            name: "readme.md",
            path: "readme.md",
            isDirectory: false,
            size: 10,
            modifiedAtUtc: date
        )
        let binary = RemoteFileEntry(
            name: "payload.bin",
            path: "payload.bin",
            isDirectory: false,
            size: 10,
            modifiedAtUtc: date
        )
        let directory = RemoteFileEntry(
            name: "notes.txt",
            path: "notes.txt",
            isDirectory: true,
            size: 0,
            modifiedAtUtc: date
        )
        let hdrImage = RemoteFileEntry(
            name: "photo.heic",
            path: "photo.heic",
            isDirectory: false,
            size: 10,
            modifiedAtUtc: date
        )
        let losslessAudio = RemoteFileEntry(
            name: "music.flac",
            path: "music.flac",
            isDirectory: false,
            size: 10,
            modifiedAtUtc: date
        )
        let quickTimeMovie = RemoteFileEntry(
            name: "clip.mov",
            path: "clip.mov",
            isDirectory: false,
            size: 10,
            modifiedAtUtc: date
        )

        #expect(text.isLikelyEditableText)
        #expect(!binary.isLikelyEditableText)
        #expect(!directory.isLikelyEditableText)
        #expect(hdrImage.isPreviewableImage)
        #expect(losslessAudio.isPlayableMedia)
        #expect(quickTimeMovie.isPlayableMedia)
        #expect(!binary.canPreviewMedia)
    }
}

@Suite(.serialized)
struct APIClientTests {
    @Test func loginRequiresEmailCodeBeforePersistingCredential() async throws {
        let store = MemoryCredentialStore()
        let challengeID = try #require(UUID(uuidString: "8EABDA9E-7B00-4DB0-A920-919B0C3755F1"))
        let session = makeMockSession { request in
            switch request.url?.path {
            case "/api/auth/login":
                #expect(request.httpMethod == "POST")
                let body = try #require(try requestBody(request))
                let json = try #require(
                    JSONSerialization.jsonObject(with: body) as? [String: String]
                )
                #expect(json["email"] == "user@example.com")
                #expect(json["password"] == "correct horse battery staple")
                return Self.response(
                    for: request,
                    json: """
                    {
                      "challengeId":"\(challengeID.uuidString)",
                      "expiresAt":"2026-07-30T08:05:12.123456789Z",
                      "resendAfterSeconds":60,
                      "message":"sent"
                    }
                    """
                )
            case "/api/auth/login/verify":
                let body = try #require(try requestBody(request))
                let json = try #require(
                    JSONSerialization.jsonObject(with: body) as? [String: String]
                )
                #expect(json["challengeId"]?.lowercased() == challengeID.uuidString.lowercased())
                #expect(json["verificationCode"] == "123456")
                return Self.response(
                    for: request,
                    json: """
                    {
                      "accessToken":"access",
                      "refreshToken":"refresh",
                      "expiresAt":"2026-07-30T08:05:12.123456789Z",
                      "email":"user@example.com"
                    }
                    """
                )
            default:
                Issue.record("Unexpected request: \(request.url?.absoluteString ?? "nil")")
                return Self.response(for: request, status: 404, json: #"{"message":"not found"}"#)
            }
        }
        let client = APIClient(
            address: try ServerAddress("https://nas.example.com"),
            keychain: store,
            session: session
        )

        let challenge = try await client.beginLogin(
            email: "user@example.com",
            password: "correct horse battery staple"
        )
        #expect(challenge.challengeId == challengeID)
        #expect(store.snapshot() == nil)

        let credential = try await client.verifyLogin(
            challengeId: challenge.challengeId,
            verificationCode: "123456"
        )

        #expect(credential.email == "user@example.com")
        #expect(store.snapshot()?.accessToken == "access")
    }

    @Test func expiredAccessTokenRefreshesBeforeListing() async throws {
        let store = MemoryCredentialStore()
        let account = "https://nas.example.com"
        try store.save(
            SessionCredential(
                accessToken: "expired",
                refreshToken: "old-refresh",
                expiresAt: .distantPast,
                email: "user@example.com"
            ),
            account: account
        )
        let counter = LockedCounter()
        let session = makeMockSession { request in
            switch request.url?.path {
            case "/api/auth/refresh":
                counter.increment()
                return Self.response(
                    for: request,
                    json: """
                    {
                      "accessToken":"fresh-access",
                      "refreshToken":"fresh-refresh",
                      "expiresAt":"2099-01-01T00:00:00Z",
                      "email":"user@example.com"
                    }
                    """
                )
            case "/api/files/list":
                #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer fresh-access")
                return Self.response(
                    for: request,
                    json: #"{"path":"","entries":[]}"#
                )
            default:
                Issue.record("Unexpected request: \(request.url?.absoluteString ?? "nil")")
                return Self.response(for: request, status: 404, json: #"{"message":"not found"}"#)
            }
        }
        let client = APIClient(
            address: try ServerAddress(account),
            keychain: store,
            session: session
        )
        _ = try await client.restoreSession()

        let result = try await client.list(path: "")

        #expect(result.entries.isEmpty)
        #expect(counter.value == 1)
    }

    @Test func anonymousLoginFailurePreservesServerMessage() async throws {
        let store = MemoryCredentialStore()
        let session = makeMockSession { request in
            Self.response(
                for: request,
                status: 401,
                json: #"{"message":"邮箱或密码错误"}"#
            )
        }
        let client = APIClient(
            address: try ServerAddress("https://nas.example.com"),
            keychain: store,
            session: session
        )

        do {
            _ = try await client.beginLogin(email: "user@example.com", password: "wrong-password")
            Issue.record("Expected login failure")
        } catch let error as APIError {
            #expect(error == .server(status: 401, message: "邮箱或密码错误"))
        }
    }

    private static func response(
        for request: URLRequest,
        status: Int = 200,
        json: String
    ) -> (HTTPURLResponse, Data) {
        let response = HTTPURLResponse(
            url: request.url!,
            statusCode: status,
            httpVersion: "HTTP/1.1",
            headerFields: ["Content-Type": "application/json"]
        )!
        return (response, Data(json.utf8))
    }
}

private func makeMockSession(
    handler: @escaping @Sendable (URLRequest) throws -> (HTTPURLResponse, Data)
) -> URLSession {
    MockURLProtocol.handler = handler
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [MockURLProtocol.self]
    return URLSession(configuration: configuration)
}

private func requestBody(_ request: URLRequest) throws -> Data? {
    if let body = request.httpBody {
        return body
    }
    guard let stream = request.httpBodyStream else {
        return nil
    }
    stream.open()
    defer { stream.close() }
    var result = Data()
    var buffer = [UInt8](repeating: 0, count: 4_096)
    while stream.hasBytesAvailable {
        let count = stream.read(&buffer, maxLength: buffer.count)
        if count < 0 {
            throw stream.streamError ?? APIError.invalidResponse
        }
        if count == 0 { break }
        result.append(buffer, count: count)
    }
    return result
}

private final class MockURLProtocol: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var handler:
        (@Sendable (URLRequest) throws -> (HTTPURLResponse, Data))?

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        do {
            let handler = try #require(Self.handler)
            let (response, data) = try handler(request)
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}

private final class MemoryCredentialStore: CredentialStoring, @unchecked Sendable {
    private let lock = NSLock()
    private var values: [String: SessionCredential] = [:]

    func save(_ credential: SessionCredential, account: String) throws {
        lock.withLock { values[account] = credential }
    }

    func load(account: String) throws -> SessionCredential? {
        lock.withLock { values[account] }
    }

    func delete(account: String) throws {
        lock.withLock { _ = values.removeValue(forKey: account) }
    }

    func snapshot() -> SessionCredential? {
        lock.withLock { values.values.first }
    }
}

private final class LockedCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var storage = 0

    var value: Int { lock.withLock { storage } }
    func increment() { lock.withLock { storage += 1 } }
}
