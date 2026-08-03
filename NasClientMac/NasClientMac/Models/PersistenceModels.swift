import Foundation
import SwiftData

@Model
final class AppPreference {
    @Attribute(.unique) var key: String
    var serverAddress: String
    var themeValue: String
    var lastEmail: String
    var lastRemotePath: String

    init(
        key: String = "primary",
        serverAddress: String = "http://127.0.0.1:6182",
        themeValue: String = AppTheme.light.rawValue,
        lastEmail: String = "",
        lastRemotePath: String = ""
    ) {
        self.key = key
        self.serverAddress = serverAddress
        self.themeValue = themeValue
        self.lastEmail = lastEmail
        self.lastRemotePath = lastRemotePath
    }
}

@Model
final class TransferRecord {
    @Attribute(.unique) var id: UUID
    var fileName: String
    var remotePath: String
    var directionValue: String
    var byteCount: Int64
    var completedAt: Date
    var succeeded: Bool

    init(
        id: UUID = UUID(),
        fileName: String,
        remotePath: String,
        direction: TransferDirection,
        byteCount: Int64,
        completedAt: Date = .now,
        succeeded: Bool
    ) {
        self.id = id
        self.fileName = fileName
        self.remotePath = remotePath
        self.directionValue = direction.rawValue
        self.byteCount = byteCount
        self.completedAt = completedAt
        self.succeeded = succeeded
    }

    var direction: TransferDirection {
        TransferDirection(rawValue: directionValue) ?? .upload
    }
}

enum TransferDirection: String, Codable, Sendable {
    case upload
    case download
}

enum AppTheme: String, CaseIterable, Codable, Sendable {
    case light
    case dark

    var title: String {
        switch self {
        case .light: "亮色"
        case .dark: "暗色"
        }
    }

    var symbolName: String {
        switch self {
        case .light: "sun.max.fill"
        case .dark: "moon.stars.fill"
        }
    }
}
