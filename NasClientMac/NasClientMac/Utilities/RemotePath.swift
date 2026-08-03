import Foundation

enum RemotePathError: LocalizedError, Equatable {
    case emptyName
    case invalidName
    case tooLong

    var errorDescription: String? {
        switch self {
        case .emptyName: "名称不能为空。"
        case .invalidName: "名称不能包含路径分隔符、控制字符、“.” 或 “..”。"
        case .tooLong: "名称过长。"
        }
    }
}

/// Client-side mirror of the server's logical path component rules.
///
/// This improves error messages before a request is sent; it is not a filesystem sandbox. Values
/// returned here must never be appended to local paths or used to address `.dir`/manifest internals.
enum RemotePath {
    static func validatedName(_ rawValue: String) throws -> String {
        let value = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty else { throw RemotePathError.emptyName }
        guard value.utf8.count <= 255 else { throw RemotePathError.tooLong }
        let invalidCharacters = CharacterSet(charactersIn: #"<>:"|?*\/"#)
        let stem = value.split(separator: ".", omittingEmptySubsequences: false)
            .first?
            .uppercased() ?? ""
        let reservedNames: Set<String> = [
            "CON", "PRN", "AUX", "NUL",
            "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
            "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"
        ]
        guard
            value != ".",
            value != "..",
            !value.hasSuffix("."),
            !value.hasSuffix(" "),
            !reservedNames.contains(stem),
            !value.unicodeScalars.contains(where: {
                CharacterSet.controlCharacters.contains($0)
                    || invalidCharacters.contains($0)
            })
        else {
            throw RemotePathError.invalidName
        }
        return value
    }

    static func validatedRelativePath(_ rawValue: String) throws -> String {
        let value = rawValue.trimmingCharacters(in: .whitespacesAndNewlines)
            .trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard !value.isEmpty else { throw RemotePathError.emptyName }
        guard value.count <= 2_048 else { throw RemotePathError.tooLong }
        let components = value.split(separator: "/", omittingEmptySubsequences: false)
        guard !components.contains(where: \.isEmpty) else {
            throw RemotePathError.invalidName
        }
        return try components
            .map { try validatedName(String($0)) }
            .joined(separator: "/")
    }

    static func join(_ parent: String, _ name: String) -> String {
        parent.isEmpty ? name : "\(parent)/\(name)"
    }

    static func parent(of path: String) -> String {
        guard let separator = path.lastIndex(of: "/") else { return "" }
        return String(path[..<separator])
    }

    static func components(of path: String) -> [(name: String, path: String)] {
        var accumulated = ""
        return path.split(separator: "/").map { component in
            let name = String(component)
            accumulated = join(accumulated, name)
            return (name, accumulated)
        }
    }
}
