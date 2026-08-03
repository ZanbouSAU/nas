import Foundation
import UniformTypeIdentifiers

struct AuthResponse: Codable, Sendable {
    let accessToken: String
    let refreshToken: String
    let expiresAt: Date
    let email: String
}

struct RegisterRequest: Encodable, Sendable {
    let email: String
    let password: String
    let confirmPassword: String
    let fullName: String?
    let challengeId: UUID
    let verificationCode: String
}

struct LoginRequest: Encodable, Sendable {
    let email: String
    let password: String
}

struct EmailCodeRequest: Encodable, Sendable {
    let email: String
}

struct VerificationRequest: Encodable, Sendable {
    let challengeId: UUID
    let verificationCode: String
}

struct ResetPasswordRequest: Encodable, Sendable {
    let challengeId: UUID
    let verificationCode: String
    let newPassword: String
    let confirmPassword: String
}

struct RequestEmailChangeCode: Encodable, Sendable {
    let newEmail: String
    let currentPassword: String
}

struct DeleteAccountRequest: Encodable, Sendable {
    let currentPassword: String
}

struct ChallengeResponse: Decodable, Sendable {
    let challengeId: UUID
    let expiresAt: Date
    let resendAfterSeconds: Int
    let message: String
}

struct RefreshRequest: Encodable, Sendable {
    let refreshToken: String
}

struct PathRequest: Encodable, Sendable {
    let path: String
}

struct TransferRequest: Encodable, Sendable {
    let source: String
    let dest: String
    let overwrite: Bool
}

struct SaveTextRequest: Encodable, Sendable {
    let path: String
    let content: String
}

struct SaveBinaryChunkRequest: Encodable, Sendable {
    let path: String
    let offset: UInt64
    let expectedSha256: String
    let dataBase64: Data
}

struct MessageResponse: Decodable, Sendable {
    let message: String
}

struct FileListResponse: Decodable, Sendable {
    let path: String
    let entries: [RemoteFileEntry]
}

struct RemoteFileEntry: Codable, Identifiable, Hashable, Sendable {
    let name: String
    let path: String
    let isDirectory: Bool
    let size: UInt64
    let modifiedAtUtc: Date

    var id: String { path }

    var fileExtension: String {
        URL(fileURLWithPath: name).pathExtension.lowercased()
    }

    var contentType: UTType? {
        guard !isDirectory, !fileExtension.isEmpty else { return nil }
        return UTType(filenameExtension: fileExtension)
    }

    var isLikelyEditableText: Bool {
        guard !isDirectory else { return false }
        if let contentType, contentType.conforms(to: .text) {
            return true
        }
        return Self.safeTextExtensions.contains(fileExtension)
    }

    var isPreviewableImage: Bool {
        !isDirectory && (
            contentType?.conforms(to: .image) == true
                || Self.imageExtensions.contains(fileExtension)
        )
    }

    var isPlayableMedia: Bool {
        !isDirectory && (
            contentType?.conforms(to: .audiovisualContent) == true
                || Self.mediaExtensions.contains(fileExtension)
        )
    }

    var canPreviewMedia: Bool { isPreviewableImage || isPlayableMedia }

    var systemImage: String {
        if isDirectory { return "folder.fill" }
        guard let contentType else { return "doc.fill" }
        if contentType.conforms(to: .image) { return "photo.fill" }
        if contentType.conforms(to: .audio) { return "waveform" }
        if contentType.conforms(to: .movie) { return "film.fill" }
        if contentType.conforms(to: .archive) { return "archivebox.fill" }
        if contentType.conforms(to: .pdf) { return "doc.richtext.fill" }
        if contentType.conforms(to: .text) { return "doc.text.fill" }
        return "doc.fill"
    }

    private static let safeTextExtensions: Set<String> = [
        "c", "cc", "conf", "cpp", "css", "csv", "env", "go", "h", "hpp",
        "html", "ini", "java", "js", "json", "kt", "log", "md", "mjs",
        "plist", "py", "rb", "rs", "sh", "sql", "swift", "toml", "ts",
        "tsx", "txt", "xml", "yaml", "yml"
    ]

    private static let imageExtensions: Set<String> = [
        "avif", "bmp", "gif", "heic", "heif", "jpeg", "jpg", "png", "tif", "tiff", "webp"
    ]

    private static let mediaExtensions: Set<String> = [
        "aac", "ac3", "aif", "aiff", "eac3", "flac", "m4a", "m4v", "mov", "mp3", "mp4", "wav"
    ]
}

struct UploadResponse: Decodable, Sendable {
    let path: String
    let size: UInt64
}

struct UploadZipResponse: Decodable, Sendable {
    let path: String
    let files: Int
    let directories: Int
    let totalBytes: UInt64
}

struct TextContentResponse: Decodable, Sendable {
    let path: String
    let content: String
    let size: UInt64
}

struct BinaryChunkResponse: Codable, Sendable {
    let path: String
    let offset: UInt64
    let fileSize: UInt64
    let sha256: String
    let dataBase64: Data
}

struct DownloadTicketResponse: Decodable, Sendable {
    let ticket: String
}

struct ErrorResponse: Decodable, Sendable {
    let message: String
}

struct SessionCredential: Codable, Sendable {
    let accessToken: String
    let refreshToken: String
    let expiresAt: Date
    let email: String

    init(accessToken: String, refreshToken: String, expiresAt: Date, email: String) {
        self.accessToken = accessToken
        self.refreshToken = refreshToken
        self.expiresAt = expiresAt
        self.email = email
    }

    init(response: AuthResponse) {
        accessToken = response.accessToken
        refreshToken = response.refreshToken
        expiresAt = response.expiresAt
        email = response.email
    }
}

enum BrowserSort: String, CaseIterable, Sendable {
    case name
    case modified
    case size

    var title: String {
        switch self {
        case .name: "名称"
        case .modified: "修改时间"
        case .size: "大小"
        }
    }
}
