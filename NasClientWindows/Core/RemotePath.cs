namespace NasClientWindows.Core;

public sealed class RemotePathException(string message) : ArgumentException(message);

/// <summary>
/// Client-side mirror of logical path rules. The server remains the final security boundary.
/// Values from this class must never be treated as local filesystem paths.
/// </summary>
public static class RemotePath
{
    private static readonly System.Buffers.SearchValues<char> InvalidCharacters =
        System.Buffers.SearchValues.Create(['<', '>', ':', '"', '|', '?', '*', '\\', '/']);
    private static readonly HashSet<string> ReservedNames = new(StringComparer.OrdinalIgnoreCase)
    {
        "CON", "PRN", "AUX", "NUL",
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"
    };

    public static string ValidateName(string rawValue)
    {
        var value = rawValue.Trim();
        if (value.Length == 0)
        {
            throw new RemotePathException("名称不能为空。");
        }

        if (System.Text.Encoding.UTF8.GetByteCount(value) > 255)
        {
            throw new RemotePathException("名称过长。");
        }

        var stem = value.Split('.', 2)[0];
        if (value is "." or ".."
            || value.EndsWith('.')
            || value.EndsWith(' ')
            || value.AsSpan().IndexOfAny(InvalidCharacters) >= 0
            || value.Any(char.IsControl)
            || ReservedNames.Contains(stem)
            || value.Equals(".nas-file-v1.json", StringComparison.OrdinalIgnoreCase))
        {
            throw new RemotePathException("名称不能包含路径分隔符、控制字符、保留名称、“.” 或 “..”。");
        }

        return value;
    }

    public static string ValidateRelativePath(string rawValue)
    {
        var value = rawValue.Trim().Trim('/');
        if (value.Length == 0)
        {
            throw new RemotePathException("路径不能为空。");
        }

        if (value.Length > 2048)
        {
            throw new RemotePathException("路径过长。");
        }

        var parts = value.Split('/');
        if (parts.Any(string.IsNullOrEmpty))
        {
            throw new RemotePathException("路径包含空组件。");
        }

        return string.Join('/', parts.Select(ValidateName));
    }

    public static string Join(string parent, string name) => string.IsNullOrEmpty(parent) ? name : $"{parent}/{name}";

    public static string Parent(string path)
    {
        var separator = path.LastIndexOf('/');
        return separator < 0 ? string.Empty : path[..separator];
    }
}
