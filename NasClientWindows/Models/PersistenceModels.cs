namespace NasClientWindows.Models;

public sealed record AppPreference(
    string ServerAddress,
    AppTheme Theme,
    string LastEmail,
    string LastRemotePath)
{
    public static AppPreference Default { get; } =
        new("http://127.0.0.1:6182", AppTheme.Light, string.Empty, string.Empty);
}

public sealed record TransferRecord(
    Guid Id,
    string FileName,
    string RemotePath,
    TransferDirection Direction,
    long ByteCount,
    DateTimeOffset CompletedAt,
    bool Succeeded)
{
    public string DirectionText => Direction == TransferDirection.Upload ? "上传" : "下载";
    public string StatusText => Succeeded ? "已完成" : "失败";
    public string ByteCountText => ByteFormatter.Format(ByteCount);
    public string CompletedText => CompletedAt.ToLocalTime().ToString("yyyy-MM-dd HH:mm:ss", System.Globalization.CultureInfo.CurrentCulture);
    public string IconGlyph => Direction == TransferDirection.Upload ? "\uE898" : "\uE896";
}

public sealed class PersistentState
{
    public AppPreference Preference { get; set; } = AppPreference.Default;
    public List<TransferRecord> Transfers { get; set; } = [];
}
