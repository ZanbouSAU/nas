using System.Text.Json;
using NasClientWindows.Models;
using NasClientWindows.Serialization;

namespace NasClientWindows.Services;

/// <summary>Persists non-secret preferences and at most 500 transfer records.</summary>
public sealed partial class SettingsRepository : IDisposable
{
    private const int MaxStateBytes = 4 * 1024 * 1024;
    private const int MaxTransferRecords = 500;
    private readonly string _path;
    private readonly SemaphoreSlim _gate = new(1, 1);
    private PersistentState? _state;

    public SettingsRepository()
    {
        _path = Path.Combine(
            AppDataPaths.LocalFolder,
            "state.json");
    }

    public async Task<PersistentState> LoadAsync(CancellationToken cancellationToken = default)
    {
        await _gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            if (_state is not null)
            {
                return Clone(_state);
            }

            if (!File.Exists(_path))
            {
                _state = new PersistentState();
                return Clone(_state);
            }

            var info = new FileInfo(_path);
            if (info.Length is <= 0 or > MaxStateBytes)
            {
                throw new InvalidDataException("本地设置文件大小无效。");
            }

            var data = await File.ReadAllBytesAsync(_path, cancellationToken).ConfigureAwait(false);
            _state = JsonSerializer.Deserialize(data, AppJsonContext.Default.PersistentState)
                ?? new PersistentState();
            _state.Transfers = _state.Transfers
                .OrderByDescending(record => record.CompletedAt)
                .Take(MaxTransferRecords)
                .ToList();
            return Clone(_state);
        }
        finally
        {
            _gate.Release();
        }
    }

    public async Task SavePreferenceAsync(AppPreference preference, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(preference);
        await MutateAsync(state => state.Preference = preference, cancellationToken).ConfigureAwait(false);
    }

    public async Task AddTransferAsync(TransferRecord record, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(record);
        await MutateAsync(state =>
        {
            state.Transfers.Insert(0, record);
            if (state.Transfers.Count > MaxTransferRecords)
            {
                state.Transfers.RemoveRange(MaxTransferRecords, state.Transfers.Count - MaxTransferRecords);
            }
        }, cancellationToken).ConfigureAwait(false);
    }

    public async Task ClearTransfersAsync(CancellationToken cancellationToken = default) =>
        await MutateAsync(state => state.Transfers.Clear(), cancellationToken).ConfigureAwait(false);

    private async Task MutateAsync(Action<PersistentState> mutation, CancellationToken cancellationToken)
    {
        await _gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            _state ??= await LoadUnlockedAsync(cancellationToken).ConfigureAwait(false);
            mutation(_state);
            var data = JsonSerializer.SerializeToUtf8Bytes(_state, AppJsonContext.Default.PersistentState);
            if (data.Length > MaxStateBytes)
            {
                throw new InvalidDataException("本地设置超过大小限制。");
            }

            await AtomicFile.WriteAsync(_path, data, cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            _gate.Release();
        }
    }

    private async Task<PersistentState> LoadUnlockedAsync(CancellationToken cancellationToken)
    {
        if (!File.Exists(_path))
        {
            return new PersistentState();
        }

        var info = new FileInfo(_path);
        if (info.Length is <= 0 or > MaxStateBytes)
        {
            throw new InvalidDataException("本地设置文件大小无效。");
        }

        var data = await File.ReadAllBytesAsync(_path, cancellationToken).ConfigureAwait(false);
        return JsonSerializer.Deserialize(data, AppJsonContext.Default.PersistentState)
            ?? new PersistentState();
    }

    private static PersistentState Clone(PersistentState source) => new()
    {
        Preference = source.Preference,
        Transfers = [.. source.Transfers]
    };

    public void Dispose() => _gate.Dispose();
}
