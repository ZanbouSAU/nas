namespace NasClientWindows.Models;

public readonly record struct TransferProgressSample(
    long BytesTransferred,
    long? TotalBytes,
    long ElapsedTicks);

public readonly record struct TransferRates(long CurrentBytesPerSecond, long AverageBytesPerSecond);

public struct TransferRateEstimator
{
    private long _lastBytes;
    private long _lastElapsedTicks;
    private double _smoothedBytesPerSecond;

    public TransferRates Sample(long bytes, long elapsedTicks)
    {
        if (bytes < _lastBytes || elapsedTicks < _lastElapsedTicks)
        {
            this = default;
        }

        if (elapsedTicks > _lastElapsedTicks && bytes >= _lastBytes)
        {
            var deltaBytes = bytes - _lastBytes;
            var deltaSeconds = (double)(elapsedTicks - _lastElapsedTicks) / System.Diagnostics.Stopwatch.Frequency;
            var instantaneous = deltaSeconds > 0 ? deltaBytes / deltaSeconds : 0;
            _smoothedBytesPerSecond = _smoothedBytesPerSecond == 0
                ? instantaneous
                : 0.3 * instantaneous + 0.7 * _smoothedBytesPerSecond;
        }

        _lastBytes = bytes;
        _lastElapsedTicks = elapsedTicks;
        var elapsedSeconds = (double)elapsedTicks / System.Diagnostics.Stopwatch.Frequency;
        var average = elapsedSeconds > 0 ? bytes / elapsedSeconds : 0;
        return new(
            (long)Math.Max(0, _smoothedBytesPerSecond),
            (long)Math.Max(0, average));
    }
}

public sealed class ActiveTransferProgress
{
    public required Guid Id { get; init; }
    public required string FileName { get; init; }
    public required string RemotePath { get; init; }
    public required TransferDirection Direction { get; init; }
    public long BytesTransferred { get; set; }
    public long? TotalBytes { get; set; }
    public long CurrentBytesPerSecond { get; set; }
    public long AverageBytesPerSecond { get; set; }
    public double? Fraction => TotalBytes is > 0 ? Math.Clamp((double)BytesTransferred / TotalBytes.Value, 0, 1) : null;
    public double ProgressValue => Math.Max(0, BytesTransferred);
    public double ProgressMaximum => TotalBytes is > 0 ? TotalBytes.Value : 1;
    public bool IsIndeterminate => TotalBytes is not > 0;
    public string Title => $"正在{(Direction == TransferDirection.Upload ? "上传" : "下载")} {FileName}";
    public string Detail => Fraction is { } fraction
        ? $"{fraction:P0} · {ByteFormatter.Format(BytesTransferred)} · {ByteFormatter.Format(CurrentBytesPerSecond)}/s"
        : $"{ByteFormatter.Format(BytesTransferred)} · {ByteFormatter.Format(CurrentBytesPerSecond)}/s";
}
