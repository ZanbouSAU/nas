using System.Diagnostics;
using System.Net;
using NasClientWindows.Models;

namespace NasClientWindows.Services;

internal sealed partial class ProgressFileContent : HttpContent
{
    private const int BufferSize = 128 * 1024;
    private static readonly TimeSpan ReportInterval = TimeSpan.FromMilliseconds(200);
    private readonly string _path;
    private readonly long _length;
    private readonly IProgress<TransferProgressSample>? _progress;

    public ProgressFileContent(string path, IProgress<TransferProgressSample>? progress)
    {
        _path = path;
        _length = new FileInfo(path).Length;
        _progress = progress;
        Headers.ContentLength = _length;
    }

    protected override Task SerializeToStreamAsync(Stream stream, TransportContext? context) =>
        SerializeCoreAsync(stream, CancellationToken.None);

    protected override Task SerializeToStreamAsync(
        Stream stream,
        TransportContext? context,
        CancellationToken cancellationToken) => SerializeCoreAsync(stream, cancellationToken);

    protected override bool TryComputeLength(out long length)
    {
        length = _length;
        return true;
    }

    private async Task SerializeCoreAsync(Stream destination, CancellationToken cancellationToken)
    {
        await using var source = new FileStream(
            _path,
            FileMode.Open,
            FileAccess.Read,
            FileShare.Read,
            BufferSize,
            FileOptions.Asynchronous | FileOptions.SequentialScan);
        var buffer = System.Buffers.ArrayPool<byte>.Shared.Rent(BufferSize);
        var stopwatch = Stopwatch.StartNew();
        var nextReport = ReportInterval;
        long written = 0;
        _progress?.Report(new TransferProgressSample(0, _length, 0));

        try
        {
            int read;
            while ((read = await source.ReadAsync(buffer.AsMemory(0, BufferSize), cancellationToken).ConfigureAwait(false)) != 0)
            {
                await destination.WriteAsync(buffer.AsMemory(0, read), cancellationToken).ConfigureAwait(false);
                written += read;
                if (stopwatch.Elapsed >= nextReport)
                {
                    _progress?.Report(new TransferProgressSample(written, _length, stopwatch.ElapsedTicks));
                    nextReport = stopwatch.Elapsed + ReportInterval;
                }
            }

            _progress?.Report(new TransferProgressSample(written, _length, stopwatch.ElapsedTicks));
        }
        finally
        {
            System.Buffers.ArrayPool<byte>.Shared.Return(buffer);
        }
    }
}
