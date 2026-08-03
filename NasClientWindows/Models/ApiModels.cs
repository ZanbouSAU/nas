using System.Text.Json.Serialization;

namespace NasClientWindows.Models;

public sealed record AuthResponse(
    string AccessToken,
    string RefreshToken,
    DateTimeOffset ExpiresAt,
    string Email);

public sealed record ChallengeResponse(
    Guid ChallengeId,
    DateTimeOffset ExpiresAt,
    int ResendAfterSeconds,
    string Message);

public sealed record MessageResponse(string Message);
public sealed record EmptyRequest;
public sealed record ErrorResponse(string Message);
public sealed record PathRequest(string Path);
public sealed record EmailCodeRequest(string Email);
public sealed record LoginRequest(string Email, string Password);
public sealed record VerificationRequest(Guid ChallengeId, string VerificationCode);
public sealed record RefreshRequest(string RefreshToken);
public sealed record DeleteAccountRequest(string CurrentPassword);
public sealed record SaveTextRequest(string Path, string Content);
public sealed record TransferRequest(string Source, string Dest, bool Overwrite);
public sealed record RequestEmailChangeCode(string NewEmail, string CurrentPassword);
public sealed record RegisterRequest(
    string Email,
    string Password,
    string ConfirmPassword,
    string? FullName,
    Guid ChallengeId,
    string VerificationCode);
public sealed record ResetPasswordRequest(
    Guid ChallengeId,
    string VerificationCode,
    string NewPassword,
    string ConfirmPassword);

public sealed record FileListResponse(string Path, IReadOnlyList<RemoteFileEntry> Entries);

public sealed record RemoteFileEntry(
    string Name,
    string Path,
    bool IsDirectory,
    ulong Size,
    DateTimeOffset ModifiedAtUtc)
{
    private static readonly HashSet<string> TextExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        "c", "cc", "conf", "cpp", "css", "csv", "env", "go", "h", "hpp",
        "html", "ini", "java", "js", "json", "kt", "log", "md", "mjs",
        "plist", "py", "rb", "rs", "sh", "sql", "swift", "toml", "ts",
        "tsx", "txt", "xml", "yaml", "yml"
    };

    private static readonly HashSet<string> ImageExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        "avif", "bmp", "gif", "heic", "heif", "jpeg", "jpg", "png", "tif", "tiff", "webp"
    };

    private static readonly HashSet<string> MediaExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        "aac", "ac3", "aif", "aiff", "eac3", "flac", "m4a", "m4v", "mov", "mp3", "mp4", "wav"
    };

    private static readonly HashSet<string> AudioExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        "aac", "ac3", "aif", "aiff", "eac3", "flac", "m4a", "mp3", "wav"
    };

    [JsonIgnore]
    public string Extension => System.IO.Path.GetExtension(Name).TrimStart('.').ToLowerInvariant();

    [JsonIgnore]
    public bool IsLikelyEditableText => !IsDirectory && TextExtensions.Contains(Extension);

    [JsonIgnore]
    public bool IsPreviewableImage => !IsDirectory && ImageExtensions.Contains(Extension);

    [JsonIgnore]
    public bool IsPlayableMedia => !IsDirectory && MediaExtensions.Contains(Extension);

    [JsonIgnore]
    public bool IsAudio => !IsDirectory && AudioExtensions.Contains(Extension);

    [JsonIgnore]
    public bool CanPreviewMedia => IsPreviewableImage || IsPlayableMedia;

    [JsonIgnore]
    public string IconGlyph => IsDirectory ? "\uE8B7" : Extension switch
    {
        "jpg" or "jpeg" or "png" or "gif" or "bmp" or "heic" or "heif" or "webp" => "\uEB9F",
        "mp3" or "wav" or "flac" or "aac" or "aif" or "aiff" => "\uE8D6",
        "mp4" or "mov" or "m4v" => "\uE8B2",
        "zip" or "7z" or "rar" or "tar" or "gz" => "\uF012",
        "txt" or "md" or "json" or "xml" or "yaml" or "yml" => "\uE8A5",
        _ => "\uE8A5"
    };

    [JsonIgnore]
    public string KindText => IsDirectory ? "文件夹" : string.IsNullOrEmpty(Extension) ? "文件" : $"{Extension.ToUpperInvariant()} 文件";

    [JsonIgnore]
    public string SizeText => IsDirectory ? "—" : ByteFormatter.Format(Size);

    [JsonIgnore]
    public string ModifiedText => ModifiedAtUtc.ToLocalTime().ToString("yyyy-MM-dd HH:mm", System.Globalization.CultureInfo.CurrentCulture);
}

public sealed record UploadResponse(string Path, ulong Size);
public sealed record UploadZipResponse(string Path, int Files, int Directories, ulong TotalBytes);
public sealed record TextContentResponse(string Path, string Content, ulong Size);
public sealed record DownloadTicketResponse(string Ticket);
public sealed record BinaryChunkResponse(
    string Path,
    ulong Offset,
    ulong FileSize,
    string Sha256,
    byte[] DataBase64);
public sealed record SaveBinaryChunkRequest(
    string Path,
    ulong Offset,
    string ExpectedSha256,
    byte[] DataBase64);

public sealed record SessionCredential(
    string AccessToken,
    string RefreshToken,
    DateTimeOffset ExpiresAt,
    string Email)
{
    public static SessionCredential FromResponse(AuthResponse response) =>
        new(response.AccessToken, response.RefreshToken, response.ExpiresAt, response.Email);
}

public enum BrowserSort { Name, Modified, Size }
public enum TransferDirection { Upload, Download }
public enum AppTheme { Light, Dark }
public enum LaunchState { Loading, SignedOut, SignedIn }

public static class ByteFormatter
{
    private static readonly string[] Units = ["B", "KB", "MB", "GB", "TB", "PB"];

    public static string Format(ulong bytes)
    {
        double value = bytes;
        var unit = 0;
        while (value >= 1024 && unit < Units.Length - 1)
        {
            value /= 1024;
            unit++;
        }

        return unit == 0 ? $"{bytes} B" : $"{value:0.##} {Units[unit]}";
    }

    public static string Format(long bytes) => Format((ulong)Math.Max(0, bytes));
}
