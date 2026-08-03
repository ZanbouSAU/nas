using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.ComponentModel;
using NasClientWindows.Core;
using NasClientWindows.Models;
using NasClientWindows.Services;

namespace NasClientWindows.ViewModels;

public sealed class UiMessageEventArgs(string message) : EventArgs
{
    public string Message { get; } = message;
}

public sealed record DownloadJob(RemoteFileEntry Entry, string DestinationPath);

/// <summary>
/// Single UI state and business orchestration boundary. Views submit user intent; networking,
/// protected credentials and persistence remain in dedicated services.
/// </summary>
public sealed partial class MainViewModel : ObservableObject, IDisposable
{
    private const int MaxConcurrentTransfers = 3;
    private const ulong MaxPreviewBytes = 8UL * 1024 * 1024 * 1024;
    private const long PreviewSpaceReserve = 128L * 1024 * 1024;
    private readonly SecureCredentialStore _credentialStore;
    private readonly SettingsRepository _settings;
    private readonly NasApiClient _client;
    private readonly List<RemoteFileEntry> _entries = [];
    private readonly Dictionary<Guid, TransferRateEstimator> _estimators = [];
    private readonly HashSet<string> _selectedPaths = new(StringComparer.Ordinal);
    private AppPreference _preference = AppPreference.Default;
    private CancellationTokenSource? _refreshSource;
    private LaunchState _launchState = LaunchState.Loading;
    private string _sessionEmail = string.Empty;
    private string _currentPath = string.Empty;
    private string _serverAddressText = AppPreference.Default.ServerAddress;
    private bool _usesUnencryptedHttp = true;
    private AppTheme _theme = AppTheme.Light;
    private bool _isLoadingFiles;
    private string _searchText = string.Empty;
    private BrowserSort _sort = BrowserSort.Name;
    private bool _sortAscending = true;
    private bool _disposed;

    public MainViewModel()
    {
        _credentialStore = new SecureCredentialStore();
        _settings = new SettingsRepository();
        _client = new NasApiClient(ServerAddress.Parse(AppPreference.Default.ServerAddress), _credentialStore);
    }

    public event EventHandler<UiMessageEventArgs>? ErrorRaised;
    public event EventHandler<UiMessageEventArgs>? MessageRaised;
    public event EventHandler? FileListLoaded;

    public ObservableCollection<RemoteFileEntry> VisibleEntries { get; } = [];
    public ObservableCollection<TransferRecord> TransferHistory { get; } = [];
    public ObservableCollection<ActiveTransferProgress> ActiveTransfers { get; } = [];

    public LaunchState LaunchState
    {
        get => _launchState;
        private set
        {
            if (SetProperty(ref _launchState, value))
            {
                OnPropertyChanged(nameof(IsSignedIn));
                OnPropertyChanged(nameof(IsSignedOut));
            }
        }
    }

    public bool IsSignedIn => LaunchState == LaunchState.SignedIn;
    public bool IsSignedOut => LaunchState == LaunchState.SignedOut;

    public string SessionEmail
    {
        get => _sessionEmail;
        private set => SetProperty(ref _sessionEmail, value);
    }

    public string CurrentPath
    {
        get => _currentPath;
        private set
        {
            if (SetProperty(ref _currentPath, value))
            {
                OnPropertyChanged(nameof(CurrentPathDisplay));
                OnPropertyChanged(nameof(CanNavigateUp));
            }
        }
    }

    public string CurrentPathDisplay => string.IsNullOrEmpty(CurrentPath) ? "根目录" : $"根目录 / {CurrentPath}";
    public bool CanNavigateUp => !string.IsNullOrEmpty(CurrentPath);

    public string ServerAddressText
    {
        get => _serverAddressText;
        private set => SetProperty(ref _serverAddressText, value);
    }

    public bool UsesUnencryptedHttp
    {
        get => _usesUnencryptedHttp;
        private set
        {
            if (SetProperty(ref _usesUnencryptedHttp, value))
            {
                OnPropertyChanged(nameof(SecurityText));
                OnPropertyChanged(nameof(SecurityGlyph));
            }
        }
    }

    public string SecurityText => UsesUnencryptedHttp ? "本地 HTTP · 未加密" : "HTTPS 加密";
    public string SecurityGlyph => UsesUnencryptedHttp ? "\uE7BA" : "\uE72E";

    public AppTheme Theme
    {
        get => _theme;
        private set
        {
            if (SetProperty(ref _theme, value))
            {
                OnPropertyChanged(nameof(IsDarkTheme));
            }
        }
    }

    public bool IsDarkTheme => Theme == AppTheme.Dark;

    public bool IsLoadingFiles
    {
        get => _isLoadingFiles;
        private set => SetProperty(ref _isLoadingFiles, value);
    }

    public string SearchText
    {
        get => _searchText;
        set
        {
            if (SetProperty(ref _searchText, value))
            {
                ApplyFilterAndSort();
            }
        }
    }

    public BrowserSort Sort
    {
        get => _sort;
        set
        {
            if (SetProperty(ref _sort, value))
            {
                ApplyFilterAndSort();
            }
        }
    }

    public bool SortAscending
    {
        get => _sortAscending;
        set
        {
            if (SetProperty(ref _sortAscending, value))
            {
                ApplyFilterAndSort();
            }
        }
    }

    public IReadOnlyList<RemoteFileEntry> SelectedEntries =>
        VisibleEntries.Where(entry => _selectedPaths.Contains(entry.Path))
            .Concat(_entries.Where(entry => _selectedPaths.Contains(entry.Path) && !VisibleEntries.Contains(entry)))
            .ToList();

    public RemoteFileEntry? SelectedEntry => SelectedEntries.Count == 1 ? SelectedEntries[0] : null;
    public int SelectionCount => _selectedPaths.Count;
    public bool IsUpdatingVisibleEntries { get; private set; }

    public bool IsPathSelected(string path) => _selectedPaths.Contains(path);

    public async Task InitializeAsync(CancellationToken cancellationToken = default)
    {
        try
        {
            var state = await _settings.LoadAsync(cancellationToken);
            _preference = state.Preference;
            Theme = _preference.Theme;
            TransferHistory.Clear();
            foreach (var record in state.Transfers)
            {
                TransferHistory.Add(record);
            }

            ServerAddress address;
            try
            {
                address = ServerAddress.Parse(_preference.ServerAddress);
            }
            catch (ServerAddressException)
            {
                address = ServerAddress.Parse(AppPreference.Default.ServerAddress);
                _preference = _preference with { ServerAddress = address.DisplayValue, LastRemotePath = string.Empty };
                await _settings.SavePreferenceAsync(_preference, cancellationToken);
            }

            _client.Configure(address);
            ServerAddressText = address.DisplayValue;
            UsesUnencryptedHttp = address.UsesUnencryptedHttp;
            var session = await _client.RestoreSessionAsync(cancellationToken);
            if (session is null)
            {
                LaunchState = LaunchState.SignedOut;
                return;
            }

            SessionEmail = session.Email;
            CurrentPath = _preference.LastRemotePath;
            LaunchState = LaunchState.SignedIn;
            await RefreshFilesAsync(cancellationToken);
        }
        catch (Exception exception) when (exception is not OperationCanceledException)
        {
            LaunchState = LaunchState.SignedOut;
            RaiseError(exception);
        }
    }

    public async Task ApplyServerAddressAsync(string value, CancellationToken cancellationToken = default)
    {
        var address = ServerAddress.Parse(value);
        _refreshSource?.Cancel();
        _client.Configure(address);
        ServerAddressText = address.DisplayValue;
        UsesUnencryptedHttp = address.UsesUnencryptedHttp;
        CurrentPath = string.Empty;
        _entries.Clear();
        VisibleEntries.Clear();
        ClearSelection();
        SessionEmail = string.Empty;
        _preference = _preference with
        {
            ServerAddress = address.DisplayValue,
            LastRemotePath = string.Empty
        };
        await _settings.SavePreferenceAsync(_preference, cancellationToken);
        var session = await _client.RestoreSessionAsync(cancellationToken);
        if (session is null)
        {
            LaunchState = LaunchState.SignedOut;
            return;
        }

        SessionEmail = session.Email;
        LaunchState = LaunchState.SignedIn;
        await RefreshFilesAsync(cancellationToken);
    }

    public async Task ToggleThemeAsync(CancellationToken cancellationToken = default)
    {
        Theme = Theme == AppTheme.Light ? AppTheme.Dark : AppTheme.Light;
        _preference = _preference with { Theme = Theme };
        await _settings.SavePreferenceAsync(_preference, cancellationToken);
    }

    public Task<ChallengeResponse> BeginLoginAsync(string email, string password, CancellationToken cancellationToken = default) =>
        _client.BeginLoginAsync(NormalizeEmail(email), password, cancellationToken);

    public async Task VerifyLoginAsync(Guid challengeId, string code, CancellationToken cancellationToken = default)
    {
        var session = await _client.VerifyLoginAsync(challengeId, NormalizeCode(code), cancellationToken);
        await FinishAuthenticationAsync(session, cancellationToken);
    }

    public Task<ChallengeResponse> RequestRegistrationCodeAsync(string email, CancellationToken cancellationToken = default) =>
        _client.RequestRegistrationCodeAsync(NormalizeEmail(email), cancellationToken);

    public async Task RegisterAsync(
        string email,
        string password,
        string confirmation,
        string fullName,
        Guid challengeId,
        string code,
        CancellationToken cancellationToken = default)
    {
        var name = fullName.Trim();
        var session = await _client.RegisterAsync(
            new RegisterRequest(
                NormalizeEmail(email),
                password,
                confirmation,
                name.Length == 0 ? null : name,
                challengeId,
                NormalizeCode(code)),
            cancellationToken);
        await FinishAuthenticationAsync(session, cancellationToken);
    }

    public Task<ChallengeResponse> RequestPasswordResetCodeAsync(string email, CancellationToken cancellationToken = default) =>
        _client.RequestPasswordResetCodeAsync(NormalizeEmail(email), cancellationToken);

    public Task<MessageResponse> ResetPasswordAsync(
        Guid challengeId,
        string code,
        string password,
        string confirmation,
        CancellationToken cancellationToken = default) =>
        _client.ResetPasswordAsync(new ResetPasswordRequest(challengeId, NormalizeCode(code), password, confirmation), cancellationToken);

    public Task<ChallengeResponse> RequestEmailChangeAsync(string newEmail, string password, CancellationToken cancellationToken = default) =>
        _client.RequestEmailChangeAsync(NormalizeEmail(newEmail), password, cancellationToken);

    public async Task ChangeEmailAsync(Guid challengeId, string code, CancellationToken cancellationToken = default)
    {
        var session = await _client.ChangeEmailAsync(challengeId, NormalizeCode(code), cancellationToken);
        SessionEmail = session.Email;
        _preference = _preference with { LastEmail = session.Email };
        await _settings.SavePreferenceAsync(_preference, cancellationToken);
        RaiseMessage("邮箱修改成功，其他设备已退出登录。");
    }

    public async Task LogoutAsync(CancellationToken cancellationToken = default)
    {
        await _client.LogoutAsync(cancellationToken);
        ClearSession();
    }

    public async Task LogoutAllAsync(CancellationToken cancellationToken = default)
    {
        await _client.LogoutAllAsync(cancellationToken);
        ClearSession();
    }

    public async Task<MessageResponse> DeleteAccountAsync(string password, CancellationToken cancellationToken = default)
    {
        var response = await _client.DeleteAccountAsync(password, cancellationToken);
        ClearSession();
        return response;
    }

    public async Task RefreshFilesAsync(CancellationToken cancellationToken = default)
    {
        if (!IsSignedIn)
        {
            return;
        }

        _refreshSource?.Cancel();
        _refreshSource?.Dispose();
        _refreshSource = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        var source = _refreshSource;
        var requestedPath = CurrentPath;
        IsLoadingFiles = true;
        try
        {
            var response = await _client.ListAsync(requestedPath, source.Token);
            if (source != _refreshSource || source.IsCancellationRequested)
            {
                return;
            }

            CurrentPath = response.Path;
            _entries.Clear();
            _entries.AddRange(response.Entries);
            _selectedPaths.IntersectWith(_entries.Select(entry => entry.Path));
            ApplyFilterAndSort();
            FileListLoaded?.Invoke(this, EventArgs.Empty);
            _preference = _preference with { LastRemotePath = response.Path };
            await _settings.SavePreferenceAsync(_preference, source.Token);
        }
        catch (OperationCanceledException) when (source.IsCancellationRequested)
        {
            // A newer navigation or refresh superseded this response.
        }
        catch (Exception exception)
        {
            HandleOperationError(exception);
        }
        finally
        {
            if (source == _refreshSource)
            {
                IsLoadingFiles = false;
            }
        }
    }

    public async Task NavigateAsync(string path, CancellationToken cancellationToken = default)
    {
        CurrentPath = path;
        ClearSelection();
        await RefreshFilesAsync(cancellationToken);
    }

    public void SetSelection(IEnumerable<RemoteFileEntry> entries)
    {
        _selectedPaths.Clear();
        foreach (var entry in entries)
        {
            _selectedPaths.Add(entry.Path);
        }

        OnPropertyChanged(nameof(SelectionCount));
        OnPropertyChanged(nameof(SelectedEntry));
        OnPropertyChanged(nameof(SelectedEntries));
    }

    public void ClearSelection()
    {
        _selectedPaths.Clear();
        OnPropertyChanged(nameof(SelectionCount));
        OnPropertyChanged(nameof(SelectedEntry));
        OnPropertyChanged(nameof(SelectedEntries));
    }

    public async Task CreateAsync(string name, bool directory, CancellationToken cancellationToken = default)
    {
        var validName = RemotePath.ValidateName(name);
        var path = RemotePath.Join(CurrentPath, validName);
        if (directory)
        {
            _ = await _client.CreateDirectoryAsync(path, cancellationToken);
        }
        else
        {
            _ = await _client.CreateFileAsync(path, cancellationToken);
        }

        RaiseMessage(directory ? "文件夹已创建。" : "文件已创建。");
        await RefreshFilesAsync(cancellationToken);
    }

    public async Task TransferSelectedAsync(string destination, bool copy, bool overwrite, CancellationToken cancellationToken = default)
    {
        var selected = SelectedEntries;
        if (selected.Count == 0)
        {
            return;
        }

        var raw = destination.Trim();
        var target = selected.Count > 1 && (raw.Length == 0 || raw == "/")
            ? string.Empty
            : RemotePath.ValidateRelativePath(raw);
        var failures = new List<string>();
        foreach (var entry in selected)
        {
            var itemTarget = selected.Count == 1 ? target : RemotePath.Join(target, entry.Name);
            try
            {
                if (copy)
                {
                    _ = await _client.CopyAsync(entry.Path, itemTarget, overwrite, cancellationToken);
                }
                else
                {
                    _ = await _client.MoveAsync(entry.Path, itemTarget, overwrite, cancellationToken);
                }
            }
            catch (Exception exception)
            {
                if (exception is ApiException { IsSessionFailure: true })
                {
                    throw;
                }

                failures.Add(entry.Name);
            }
        }

        ClearSelection();
        await RefreshFilesAsync(cancellationToken);
        if (failures.Count > 0)
        {
            throw new InvalidOperationException($"批量{(copy ? "复制" : "移动")}未全部完成：{string.Join("、", failures.Take(3))}");
        }

        RaiseMessage($"已{(copy ? "复制" : "移动")} {selected.Count} 个项目。");
    }

    public async Task DeleteSelectedAsync(CancellationToken cancellationToken = default)
    {
        var selected = SelectedEntries;
        var failures = new List<string>();
        foreach (var entry in selected)
        {
            try
            {
                _ = await _client.DeleteAsync(entry.Path, entry.IsDirectory, cancellationToken);
            }
            catch (Exception exception)
            {
                if (exception is ApiException { IsSessionFailure: true })
                {
                    throw;
                }

                failures.Add(entry.Name);
            }
        }

        ClearSelection();
        await RefreshFilesAsync(cancellationToken);
        if (failures.Count > 0)
        {
            throw new InvalidOperationException($"批量删除未全部完成：{string.Join("、", failures.Take(3))}");
        }

        RaiseMessage($"已删除 {selected.Count} 个项目。");
    }

    public Task<TextContentResponse> LoadTextAsync(RemoteFileEntry entry, CancellationToken cancellationToken = default) =>
        _client.ReadTextAsync(entry.Path, cancellationToken);

    public async Task SaveTextAsync(string path, string content, CancellationToken cancellationToken = default)
    {
        _ = await _client.SaveTextAsync(path, content, cancellationToken);
        RaiseMessage("文本已保存。");
        await RefreshFilesAsync(cancellationToken);
    }

    public Task<BinaryChunkResponse> LoadBinaryChunkAsync(string path, ulong offset, CancellationToken cancellationToken = default) =>
        _client.ReadBinaryChunkAsync(path, offset, cancellationToken: cancellationToken);

    public async Task<BinaryChunkResponse> SaveBinaryChunkAsync(BinaryChunkResponse chunk, byte[] data, CancellationToken cancellationToken = default)
    {
        var response = await _client.SaveBinaryChunkAsync(chunk, data, cancellationToken);
        RaiseMessage("十六进制分页已保存。");
        await RefreshFilesAsync(cancellationToken);
        return response;
    }

    public async Task UploadFilesAsync(
        IReadOnlyList<string> localPaths,
        bool unzipArchives,
        bool overwrite,
        CancellationToken cancellationToken = default)
    {
        var failures = new ConcurrentQueue<string>();
        await RunBoundedAsync(localPaths, MaxConcurrentTransfers, async path =>
        {
            var name = Path.GetFileName(path);
            Guid? transferId = null;
            try
            {
                var validName = RemotePath.ValidateName(name);
                var unzip = unzipArchives && Path.GetExtension(path).Equals(".zip", StringComparison.OrdinalIgnoreCase);
                if (unzipArchives && !unzip)
                {
                    throw new InvalidOperationException("上传并解压仅支持 ZIP 文件。");
                }

                var remotePath = unzip ? CurrentPath : RemotePath.Join(CurrentPath, validName);
                var length = new FileInfo(path).Length;
                transferId = BeginTransfer(validName, remotePath, TransferDirection.Upload, length);
                var progress = new Progress<TransferProgressSample>(sample => UpdateTransfer(transferId.Value, sample));
                var response = await _client.UploadAsync(path, remotePath, overwrite, unzip, progress, cancellationToken);
                await AddTransferAsync(validName, response.Path, TransferDirection.Upload, (long)Math.Min(response.Size, long.MaxValue), true, cancellationToken);
            }
            catch (Exception exception)
            {
                failures.Enqueue(name);
                await AddTransferAsync(name, CurrentPath, TransferDirection.Upload, 0, false, CancellationToken.None);
                if (exception is ApiException { IsSessionFailure: true })
                {
                    HandleOperationError(exception);
                }
            }
            finally
            {
                if (transferId is { } id)
                {
                    FinishTransfer(id);
                }
            }
        }).ConfigureAwait(true);

        await RefreshFilesAsync(cancellationToken);
        if (!failures.IsEmpty)
        {
            throw new InvalidOperationException($"部分文件上传失败：{string.Join("、", failures.Take(3))}");
        }

        RaiseMessage("上传任务已完成。");
    }

    public async Task DownloadFilesAsync(IReadOnlyList<DownloadJob> jobs, CancellationToken cancellationToken = default)
    {
        var failures = new ConcurrentQueue<string>();
        await RunBoundedAsync(jobs, MaxConcurrentTransfers, async job =>
        {
            var transferId = BeginTransfer(
                job.Entry.Name,
                job.Entry.Path,
                TransferDirection.Download,
                job.Entry.Size > long.MaxValue ? null : (long)job.Entry.Size);
            try
            {
                var progress = new Progress<TransferProgressSample>(sample => UpdateTransfer(transferId, sample));
                var downloaded = await _client.DownloadAsync(job.Entry.Path, progress, cancellationToken);
                try
                {
                    await DownloadedFileInstaller.InstallAsync(downloaded.Path, job.DestinationPath, cancellationToken);
                }
                finally
                {
                    File.Delete(downloaded.Path);
                }

                await AddTransferAsync(Path.GetFileName(job.DestinationPath), job.Entry.Path, TransferDirection.Download, downloaded.ByteCount, true, cancellationToken);
            }
            catch (Exception exception)
            {
                failures.Enqueue(job.Entry.Name);
                await AddTransferAsync(job.Entry.Name, job.Entry.Path, TransferDirection.Download, 0, false, CancellationToken.None);
                if (exception is ApiException { IsSessionFailure: true })
                {
                    HandleOperationError(exception);
                }
            }
            finally
            {
                FinishTransfer(transferId);
            }
        }).ConfigureAwait(true);

        ClearSelection();
        if (!failures.IsEmpty)
        {
            throw new InvalidOperationException($"部分文件下载失败：{string.Join("、", failures.Take(3))}");
        }

        RaiseMessage("下载任务已完成。");
    }

    public async Task<DownloadedFile> PreparePreviewAsync(RemoteFileEntry entry, CancellationToken cancellationToken = default)
    {
        if (!entry.CanPreviewMedia)
        {
            throw new InvalidOperationException("此文件类型不支持系统预览。");
        }

        if (entry.Size > MaxPreviewBytes)
        {
            throw new InvalidOperationException("单个预览文件不能超过 8 GiB。");
        }

        var temporaryRoot = AppDataPaths.TemporaryFolder;
        var drive = new DriveInfo(Path.GetPathRoot(temporaryRoot)!);
        var required = entry.Size > long.MaxValue ? long.MaxValue : (long)entry.Size + PreviewSpaceReserve;
        if (drive.AvailableFreeSpace < required)
        {
            throw new IOException("临时磁盘空间不足，无法准备媒体预览。");
        }

        var id = BeginTransfer(entry.Name, entry.Path, TransferDirection.Download, (long)entry.Size);
        try
        {
            var progress = new Progress<TransferProgressSample>(sample => UpdateTransfer(id, sample));
            var downloaded = await _client.DownloadAsync(entry.Path, progress, cancellationToken);
            await AddTransferAsync(entry.Name, entry.Path, TransferDirection.Download, downloaded.ByteCount, true, cancellationToken);
            return downloaded;
        }
        catch
        {
            await AddTransferAsync(entry.Name, entry.Path, TransferDirection.Download, 0, false, CancellationToken.None);
            throw;
        }
        finally
        {
            FinishTransfer(id);
        }
    }

    public async Task ClearTransferHistoryAsync(CancellationToken cancellationToken = default)
    {
        await _settings.ClearTransfersAsync(cancellationToken);
        TransferHistory.Clear();
        RaiseMessage("传输记录已清空。");
    }

    public void HandleOperationError(Exception exception)
    {
        if (exception is ApiException { IsSessionFailure: true })
        {
            ClearSession();
        }

        RaiseError(exception);
    }

    private async Task FinishAuthenticationAsync(SessionCredential session, CancellationToken cancellationToken)
    {
        SessionEmail = session.Email;
        CurrentPath = string.Empty;
        LaunchState = LaunchState.SignedIn;
        _preference = _preference with { LastEmail = session.Email, LastRemotePath = string.Empty };
        await _settings.SavePreferenceAsync(_preference, cancellationToken);
        await RefreshFilesAsync(cancellationToken);
    }

    private void ClearSession()
    {
        _refreshSource?.Cancel();
        LaunchState = LaunchState.SignedOut;
        SessionEmail = string.Empty;
        _entries.Clear();
        VisibleEntries.Clear();
        ClearSelection();
    }

    private void ApplyFilterAndSort()
    {
        IEnumerable<RemoteFileEntry> query = _entries;
        if (!string.IsNullOrWhiteSpace(SearchText))
        {
            query = query.Where(entry => entry.Name.Contains(SearchText, StringComparison.CurrentCultureIgnoreCase));
        }

        IOrderedEnumerable<RemoteFileEntry> ordered = query
            .OrderByDescending(entry => entry.IsDirectory);
        ordered = Sort switch
        {
            BrowserSort.Modified => SortAscending
                ? ordered.ThenBy(entry => entry.ModifiedAtUtc)
                : ordered.ThenByDescending(entry => entry.ModifiedAtUtc),
            BrowserSort.Size => SortAscending
                ? ordered.ThenBy(entry => entry.Size).ThenBy(entry => entry.Name, StringComparer.CurrentCultureIgnoreCase)
                : ordered.ThenByDescending(entry => entry.Size).ThenByDescending(entry => entry.Name, StringComparer.CurrentCultureIgnoreCase),
            _ => SortAscending
                ? ordered.ThenBy(entry => entry.Name, StringComparer.CurrentCultureIgnoreCase)
                : ordered.ThenByDescending(entry => entry.Name, StringComparer.CurrentCultureIgnoreCase)
        };

        IsUpdatingVisibleEntries = true;
        try
        {
            VisibleEntries.Clear();
            foreach (var entry in ordered)
            {
                VisibleEntries.Add(entry);
            }
        }
        finally
        {
            IsUpdatingVisibleEntries = false;
        }

        OnPropertyChanged(nameof(VisibleEntries));
    }

    private Guid BeginTransfer(string fileName, string remotePath, TransferDirection direction, long? totalBytes)
    {
        var id = Guid.NewGuid();
        ActiveTransfers.Add(new ActiveTransferProgress
        {
            Id = id,
            FileName = fileName,
            RemotePath = remotePath,
            Direction = direction,
            TotalBytes = totalBytes is > 0 ? totalBytes : null
        });
        _estimators[id] = default;
        return id;
    }

    private void UpdateTransfer(Guid id, TransferProgressSample sample)
    {
        var index = ActiveTransfers.ToList().FindIndex(item => item.Id == id);
        if (index < 0 || !_estimators.TryGetValue(id, out var estimator))
        {
            return;
        }

        var original = ActiveTransfers[index];
        var rates = estimator.Sample(sample.BytesTransferred, sample.ElapsedTicks);
        _estimators[id] = estimator;
        ActiveTransfers[index] = new ActiveTransferProgress
        {
            Id = original.Id,
            FileName = original.FileName,
            RemotePath = original.RemotePath,
            Direction = original.Direction,
            BytesTransferred = Math.Max(0, sample.BytesTransferred),
            TotalBytes = sample.TotalBytes is > 0 ? sample.TotalBytes : original.TotalBytes,
            CurrentBytesPerSecond = rates.CurrentBytesPerSecond,
            AverageBytesPerSecond = rates.AverageBytesPerSecond
        };
    }

    private void FinishTransfer(Guid id)
    {
        var item = ActiveTransfers.FirstOrDefault(value => value.Id == id);
        if (item is not null)
        {
            ActiveTransfers.Remove(item);
        }

        _estimators.Remove(id);
    }

    private async Task AddTransferAsync(
        string fileName,
        string remotePath,
        TransferDirection direction,
        long byteCount,
        bool succeeded,
        CancellationToken cancellationToken)
    {
        var record = new TransferRecord(
            Guid.NewGuid(),
            fileName,
            remotePath,
            direction,
            Math.Max(0, byteCount),
            DateTimeOffset.UtcNow,
            succeeded);
        await _settings.AddTransferAsync(record, cancellationToken);
        TransferHistory.Insert(0, record);
        while (TransferHistory.Count > 500)
        {
            TransferHistory.RemoveAt(TransferHistory.Count - 1);
        }
    }

    private static async Task RunBoundedAsync<T>(IReadOnlyList<T> items, int limit, Func<T, Task> operation)
    {
        if (items.Count == 0)
        {
            return;
        }

        var next = -1;
        async Task WorkerAsync()
        {
            while (true)
            {
                var index = Interlocked.Increment(ref next);
                if (index >= items.Count)
                {
                    return;
                }

                await operation(items[index]);
            }
        }

        var workers = Enumerable.Range(0, Math.Min(limit, items.Count))
            .Select(_ => WorkerAsync())
            .ToArray();
        await Task.WhenAll(workers);
    }

    private static string NormalizeEmail(string email) => email.Trim();

    private static string NormalizeCode(string code)
    {
        var normalized = new string(code.Where(character => character is >= '0' and <= '9').Take(6).ToArray());
        if (normalized.Length != 6)
        {
            throw new ArgumentException("请输入 6 位 ASCII 数字验证码。", nameof(code));
        }

        return normalized;
    }

    private void RaiseError(Exception exception)
    {
#if DEBUG
        App.WriteDebugFailure(exception);
#endif
        var message = exception switch
        {
            ApiException api => api.Message,
            ArgumentException argument => argument.Message,
            IOException io => io.Message,
            _ => "操作失败，请稍后重试。"
        };
        ErrorRaised?.Invoke(this, new UiMessageEventArgs(message));
    }

    private void RaiseMessage(string message) => MessageRaised?.Invoke(this, new UiMessageEventArgs(message));

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        _refreshSource?.Cancel();
        _refreshSource?.Dispose();
        _client.Dispose();
        _credentialStore.Dispose();
        _settings.Dispose();
    }
}
