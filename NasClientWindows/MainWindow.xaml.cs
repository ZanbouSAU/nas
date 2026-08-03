using System.Collections.Specialized;
using System.ComponentModel;
using System.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Windowing;
using Microsoft.Windows.Storage.Pickers;
using NasClientWindows.Core;
using NasClientWindows.Models;
using NasClientWindows.Services;
using NasClientWindows.ViewModels;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Graphics;
using Windows.Graphics.Imaging;
using Windows.Storage;

namespace NasClientWindows;

public sealed partial class MainWindow : Window
{
    private const double MaxDecodedPreviewDimension = 8192;
    private const double MaxDecodedPreviewPixels = 64 * 1024 * 1024;
    private readonly DispatcherTimer _resendTimer = new() { Interval = TimeSpan.FromSeconds(1) };
    private AuthMode _authMode = AuthMode.Login;
    private ChallengeResponse? _authChallenge;
    private DateTimeOffset _resendAvailableAt = DateTimeOffset.MinValue;
    private bool _initialized;
    private bool _busy;
    private bool _restoringSelection;

    public MainWindow()
    {
        ViewModel = new MainViewModel();
        // XAML can raise default-selection events while InitializeComponent is still running.
        // Construct state first so those handlers never observe a partially initialized window.
        InitializeComponent();
        RootGrid.DataContext = ViewModel;
        RootGrid.Loaded += OnRootLoaded;
        Closed += OnClosed;
        ViewModel.PropertyChanged += OnViewModelPropertyChanged;
        ViewModel.ErrorRaised += OnErrorRaised;
        ViewModel.MessageRaised += OnMessageRaised;
        ViewModel.FileListLoaded += OnFileListLoaded;
        ViewModel.VisibleEntries.CollectionChanged += OnEntriesChanged;
        ViewModel.TransferHistory.CollectionChanged += OnHistoryChanged;
        ViewModel.ActiveTransfers.CollectionChanged += OnActiveTransfersChanged;
        _resendTimer.Tick += OnResendTimerTick;
        FilesNavigationItem.IsSelected = true;
        ConfigureWindow();
    }

    public MainViewModel ViewModel { get; }

    private void ConfigureWindow()
    {
        // SetIcon(string) accepts only a fully qualified .ico path. The file is packaged as
        // Content, while the manifest PNG assets independently serve Start, Search and tiles.
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "favicon.ico"));

        var displayArea = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary);
        if (displayArea is null)
        {
            return;
        }

        var workArea = displayArea.WorkArea;
        var bounds = WindowLayout.CenteredInWorkArea(
            workArea.X,
            workArea.Y,
            workArea.Width,
            workArea.Height);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));
    }

    private async void OnRootLoaded(object sender, RoutedEventArgs e)
    {
        if (_initialized)
        {
            return;
        }

        _initialized = true;
        UpdateTheme();
        await ViewModel.InitializeAsync();
        UpdateLaunchState();
        UpdateFileState();
        UpdateHistoryState();
    }

    private void OnClosed(object sender, WindowEventArgs args)
    {
        _resendTimer.Stop();
        ViewModel.Dispose();
    }

    private void OnViewModelPropertyChanged(object? sender, PropertyChangedEventArgs e)
    {
        switch (e.PropertyName)
        {
            case nameof(MainViewModel.LaunchState):
                UpdateLaunchState();
                break;
            case nameof(MainViewModel.Theme):
                UpdateTheme();
                break;
            case nameof(MainViewModel.IsLoadingFiles):
            case nameof(MainViewModel.SearchText):
                UpdateFileState();
                break;
            case nameof(MainViewModel.SelectionCount):
                UpdateSelectionCommands();
                break;
            case nameof(MainViewModel.VisibleEntries):
                RestoreFileSelection();
                break;
            case nameof(MainViewModel.CanNavigateUp):
                NavigateUpButton.IsEnabled = ViewModel.CanNavigateUp;
                break;
        }
    }

    private void OnEntriesChanged(object? sender, NotifyCollectionChangedEventArgs e) => UpdateFileState();
    private void OnHistoryChanged(object? sender, NotifyCollectionChangedEventArgs e) => UpdateHistoryState();
    private void OnActiveTransfersChanged(object? sender, NotifyCollectionChangedEventArgs e) =>
        TransferOverlay.Visibility = ViewModel.ActiveTransfers.Count > 0 ? Visibility.Visible : Visibility.Collapsed;

    private void OnErrorRaised(object? sender, UiMessageEventArgs e) => ShowInfo(e.Message, InfoBarSeverity.Error);
    private void OnMessageRaised(object? sender, UiMessageEventArgs e) => ShowInfo(e.Message, InfoBarSeverity.Success);

    private void OnFileListLoaded(object? sender, EventArgs e)
    {
        if (GlobalInfoBar.IsOpen && GlobalInfoBar.Severity == InfoBarSeverity.Error)
        {
            GlobalInfoBar.IsOpen = false;
        }
    }

    private void UpdateLaunchState()
    {
        LaunchGrid.Visibility = ViewModel.LaunchState == LaunchState.Loading ? Visibility.Visible : Visibility.Collapsed;
        AuthenticationGrid.Visibility = ViewModel.IsSignedOut ? Visibility.Visible : Visibility.Collapsed;
        AppNavigation.Visibility = ViewModel.IsSignedIn ? Visibility.Visible : Visibility.Collapsed;
        if (ViewModel.IsSignedOut)
        {
            ResetAuthentication(clearEmail: false);
        }
    }

    private void UpdateTheme()
    {
        RootGrid.RequestedTheme = ViewModel.IsDarkTheme ? ElementTheme.Dark : ElementTheme.Light;
        var glyph = ViewModel.IsDarkTheme ? "\uE706" : "\uE708";
        AuthThemeIcon.Glyph = glyph;
        ShellThemeIcon.Glyph = glyph;
    }

    private void UpdateFileState()
    {
        var hasEntries = ViewModel.VisibleEntries.Count > 0;
        var loadingEmpty = ViewModel.IsLoadingFiles && !hasEntries;
        FilesLoadingState.Visibility = loadingEmpty ? Visibility.Visible : Visibility.Collapsed;
        FilesEmptyState.Visibility = !loadingEmpty && !hasEntries ? Visibility.Visible : Visibility.Collapsed;
        FilesList.Visibility = hasEntries ? Visibility.Visible : Visibility.Collapsed;
        FilesEmptyTitle.Text = string.IsNullOrWhiteSpace(ViewModel.SearchText) ? "此文件夹为空" : "没有匹配的文件";
        FilesEmptyDescription.Text = string.IsNullOrWhiteSpace(ViewModel.SearchText) ? "上传文件或创建新项目。" : "请尝试其他关键词。";
        NavigateUpButton.IsEnabled = ViewModel.CanNavigateUp;
        UpdateSelectionCommands();
    }

    private void UpdateHistoryState()
    {
        var empty = ViewModel.TransferHistory.Count == 0;
        TransfersEmptyState.Visibility = empty ? Visibility.Visible : Visibility.Collapsed;
        TransferHistoryList.Visibility = empty ? Visibility.Collapsed : Visibility.Visible;
    }

    private void UpdateSelectionCommands()
    {
        var selected = ViewModel.SelectedEntries;
        var any = selected.Count > 0;
        var singleFile = selected.Count == 1 && !selected[0].IsDirectory;
        DownloadButton.IsEnabled = any;
        MoveButton.IsEnabled = any;
        CopyButton.IsEnabled = any;
        DeleteButton.IsEnabled = any;
        TextEditButton.IsEnabled = singleFile;
        HexEditButton.IsEnabled = singleFile;
        PreviewButton.IsEnabled = singleFile && selected[0].CanPreviewMedia;
    }

    private void ShowInfo(string message, InfoBarSeverity severity)
    {
        GlobalInfoBar.Message = message;
        GlobalInfoBar.Severity = severity;
        GlobalInfoBar.IsOpen = true;
    }

    private async Task RunBusyAsync(Func<Task> operation, string message)
    {
        if (_busy)
        {
            return;
        }

        _busy = true;
        BusyText.Text = message;
        BusyOverlay.Visibility = Visibility.Visible;
        try
        {
            await operation();
        }
        catch (Exception exception)
        {
            ViewModel.HandleOperationError(exception);
        }
        finally
        {
            BusyOverlay.Visibility = Visibility.Collapsed;
            _busy = false;
        }
    }

    private async Task<ContentDialogResult> ShowDialogAsync(ContentDialog dialog)
    {
        dialog.XamlRoot = RootGrid.XamlRoot;
        return await dialog.ShowAsync();
    }

    private async void OnThemeToggleClick(object sender, RoutedEventArgs e) =>
        await RunBusyAsync(() => ViewModel.ToggleThemeAsync(), "正在保存主题…");

    private async void OnServerSettingsClick(object sender, RoutedEventArgs e)
    {
        var addressBox = new TextBox
        {
            Header = "服务器地址",
            Text = ViewModel.ServerAddressText,
            PlaceholderText = "https://example.com:8443"
        };
        var note = new TextBlock
        {
            Text = "公网地址必须使用 HTTPS；HTTP 仅允许回环或私有局域网。切换服务器会隔离并重新载入该地址的安全会话。",
            TextWrapping = TextWrapping.Wrap,
            Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"]
        };
        var content = new StackPanel { Spacing = 12 };
        content.Children.Add(addressBox);
        content.Children.Add(note);
        var dialog = new ContentDialog
        {
            Title = "服务器设置",
            Content = content,
            PrimaryButtonText = "保存",
            CloseButtonText = "取消",
            DefaultButton = ContentDialogButton.Primary
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            await RunBusyAsync(() => ViewModel.ApplyServerAddressAsync(addressBox.Text), "正在切换服务器…");
        }
    }

    private void OnAuthModeChanged(object sender, RoutedEventArgs e)
    {
        if (!_initialized)
        {
            return;
        }

        _authMode = RegisterModeButton.IsChecked == true
            ? AuthMode.Register
            : ResetModeButton.IsChecked == true ? AuthMode.PasswordReset : AuthMode.Login;
        ResetAuthentication(clearEmail: true);
        UpdateAuthenticationForm();
    }

    private void UpdateAuthenticationForm()
    {
        var challenged = _authChallenge is not null;
        AuthNameBox.Visibility = _authMode == AuthMode.Register ? Visibility.Visible : Visibility.Collapsed;
        AuthConfirmationBox.Visibility = _authMode is AuthMode.Register or AuthMode.PasswordReset && challenged
            ? Visibility.Visible
            : Visibility.Collapsed;
        AuthPasswordBox.Visibility = _authMode switch
        {
            AuthMode.Login => challenged ? Visibility.Collapsed : Visibility.Visible,
            AuthMode.PasswordReset => challenged ? Visibility.Visible : Visibility.Collapsed,
            _ => Visibility.Visible
        };
        AuthCodePanel.Visibility = _authMode == AuthMode.Register || challenged ? Visibility.Visible : Visibility.Collapsed;
        SendCodeButton.Visibility = _authMode == AuthMode.Login ? Visibility.Collapsed : Visibility.Visible;
        ResetChallengeButton.Visibility = challenged ? Visibility.Visible : Visibility.Collapsed;
        AuthEmailBox.IsEnabled = !challenged;
        AuthPasswordBox.Header = _authMode == AuthMode.PasswordReset ? "新密码" : "密码";

        switch (_authMode)
        {
            case AuthMode.Login:
                AuthIcon.Glyph = "\uE77B";
                AuthTitle.Text = "Nas Client";
                AuthSubtitle.Text = challenged ? $"验证码已发送至 {MaskEmail(AuthEmailBox.Text)}" : "密码验证后还需邮箱验证码";
                AuthSubmitButton.Content = challenged ? "验证并登录" : "发送登录验证码";
                break;
            case AuthMode.Register:
                AuthIcon.Glyph = "\uECC8";
                AuthTitle.Text = "创建账户";
                AuthSubtitle.Text = "验证邮箱后创建安全的个人空间";
                AuthSubmitButton.Content = "验证并创建账户";
                break;
            case AuthMode.PasswordReset:
                AuthIcon.Glyph = "\uE72E";
                AuthTitle.Text = "重置密码";
                AuthSubtitle.Text = challenged ? "输入验证码并设置新密码" : "使用邮箱验证码设置新密码";
                AuthSubmitButton.Content = challenged ? "重置密码" : "发送重置验证码";
                break;
        }

        UpdateResendButton();
    }

    private async void OnSendCodeClick(object sender, RoutedEventArgs e)
    {
        if (!ValidateEmail())
        {
            return;
        }

        await RunBusyAsync(async () =>
        {
            var challenge = _authMode == AuthMode.Register
                ? await ViewModel.RequestRegistrationCodeAsync(AuthEmailBox.Text)
                : await ViewModel.RequestPasswordResetCodeAsync(AuthEmailBox.Text);
            ApplyChallenge(challenge);
            ShowInfo(challenge.Message, InfoBarSeverity.Informational);
        }, "正在发送验证码…");
    }

    private async void OnAuthSubmitClick(object sender, RoutedEventArgs e)
    {
        if (!ValidateEmail())
        {
            return;
        }

        await RunBusyAsync(async () =>
        {
            switch (_authMode)
            {
                case AuthMode.Login:
                    if (_authChallenge is null)
                    {
                        ValidatePassword(AuthPasswordBox.Password);
                        ApplyChallenge(await ViewModel.BeginLoginAsync(AuthEmailBox.Text, AuthPasswordBox.Password));
                        AuthPasswordBox.Password = string.Empty;
                    }
                    else
                    {
                        ValidateCode(AuthCodeBox.Text);
                        await ViewModel.VerifyLoginAsync(_authChallenge.ChallengeId, AuthCodeBox.Text);
                        ResetAuthentication(clearEmail: false);
                    }

                    break;
                case AuthMode.Register:
                    if (_authChallenge is null)
                    {
                        throw new InvalidOperationException("请先发送邮箱验证码。");
                    }

                    ValidateNewPassword();
                    ValidateCode(AuthCodeBox.Text);
                    await ViewModel.RegisterAsync(
                        AuthEmailBox.Text,
                        AuthPasswordBox.Password,
                        AuthConfirmationBox.Password,
                        AuthNameBox.Text,
                        _authChallenge.ChallengeId,
                        AuthCodeBox.Text);
                    ResetAuthentication(clearEmail: false);
                    break;
                case AuthMode.PasswordReset:
                    if (_authChallenge is null)
                    {
                        ApplyChallenge(await ViewModel.RequestPasswordResetCodeAsync(AuthEmailBox.Text));
                        break;
                    }

                    ValidateNewPassword();
                    ValidateCode(AuthCodeBox.Text);
                    var response = await ViewModel.ResetPasswordAsync(
                        _authChallenge.ChallengeId,
                        AuthCodeBox.Text,
                        AuthPasswordBox.Password,
                        AuthConfirmationBox.Password);
                    ShowInfo(response.Message, InfoBarSeverity.Success);
                    LoginModeButton.IsChecked = true;
                    break;
            }
        }, "正在验证…");
    }

    private void OnResetChallengeClick(object sender, RoutedEventArgs e)
    {
        ResetAuthentication(clearEmail: false);
        UpdateAuthenticationForm();
    }

    private void ApplyChallenge(ChallengeResponse challenge)
    {
        _authChallenge = challenge;
        _resendAvailableAt = DateTimeOffset.UtcNow.AddSeconds(Math.Max(0, challenge.ResendAfterSeconds));
        AuthCodeBox.Text = string.Empty;
        _resendTimer.Start();
        UpdateAuthenticationForm();
    }

    private void ResetAuthentication(bool clearEmail)
    {
        _authChallenge = null;
        _resendAvailableAt = DateTimeOffset.MinValue;
        _resendTimer.Stop();
        AuthPasswordBox.Password = string.Empty;
        AuthConfirmationBox.Password = string.Empty;
        AuthCodeBox.Text = string.Empty;
        if (clearEmail)
        {
            AuthEmailBox.Text = string.Empty;
            AuthNameBox.Text = string.Empty;
        }

        UpdateAuthenticationForm();
    }

    private void OnResendTimerTick(object? sender, object e)
    {
        UpdateResendButton();
        if (DateTimeOffset.UtcNow >= _resendAvailableAt)
        {
            _resendTimer.Stop();
        }
    }

    private void UpdateResendButton()
    {
        var seconds = (int)Math.Ceiling((_resendAvailableAt - DateTimeOffset.UtcNow).TotalSeconds);
        SendCodeButton.IsEnabled = seconds <= 0;
        SendCodeButton.Content = seconds > 0 ? $"{seconds} 秒" : _authChallenge is null ? "发送验证码" : "重新发送";
    }

    private void OnVerificationCodeBeforeChanging(TextBox sender, TextBoxBeforeTextChangingEventArgs args) =>
        args.Cancel = args.NewText.Any(character => character is < '0' or > '9');

    private bool ValidateEmail()
    {
        var email = AuthEmailBox.Text.Trim();
        if (email.Length is > 0 and <= 254 && email.Contains('@', StringComparison.Ordinal))
        {
            return true;
        }

        ShowInfo("请输入有效邮箱地址。", InfoBarSeverity.Warning);
        return false;
    }

    private static void ValidatePassword(string password)
    {
        var bytes = Encoding.UTF8.GetByteCount(password);
        if (bytes is < 8 or > 72)
        {
            throw new ArgumentException("密码必须为 8–72 个 UTF-8 字节。");
        }
    }

    private void ValidateNewPassword()
    {
        ValidatePassword(AuthPasswordBox.Password);
        if (!string.Equals(AuthPasswordBox.Password, AuthConfirmationBox.Password, StringComparison.Ordinal))
        {
            throw new ArgumentException("两次输入的密码不一致。");
        }
    }

    private static void ValidateCode(string code)
    {
        if (code.Length != 6 || code.Any(character => character is < '0' or > '9'))
        {
            throw new ArgumentException("请输入 6 位 ASCII 数字验证码。");
        }
    }

    private static string MaskEmail(string email)
    {
        var parts = email.Split('@', 2);
        return parts.Length == 2 && parts[0].Length > 0 ? $"{parts[0][0]}***@{parts[1]}" : email;
    }

    private async void OnNavigationSelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.IsSettingsSelected)
        {
            await ShowSettingsFromNavigationAsync();
            FilesNavigationItem.IsSelected = true;
            return;
        }

        var tag = (args.SelectedItemContainer as NavigationViewItem)?.Tag as string;
        var transfers = tag == "transfers";
        FilesPage.Visibility = transfers ? Visibility.Collapsed : Visibility.Visible;
        TransfersPage.Visibility = transfers ? Visibility.Visible : Visibility.Collapsed;
    }

    private async Task ShowSettingsFromNavigationAsync()
    {
        OnServerSettingsClick(this, new RoutedEventArgs());
        await Task.CompletedTask;
    }

    private async void OnNavigateUpClick(object sender, RoutedEventArgs e) =>
        await ViewModel.NavigateAsync(RemotePath.Parent(ViewModel.CurrentPath));

    private async void OnNavigateRootClick(object sender, RoutedEventArgs e) => await ViewModel.NavigateAsync(string.Empty);
    private async void OnRefreshClick(object sender, RoutedEventArgs e) => await ViewModel.RefreshFilesAsync();

    private void OnSearchTextChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason == AutoSuggestionBoxTextChangeReason.UserInput)
        {
            ViewModel.SearchText = sender.Text;
        }
    }

    private void OnSortChanged(object sender, SelectionChangedEventArgs e)
    {
        ViewModel.Sort = SortBox.SelectedIndex switch
        {
            1 => BrowserSort.Modified,
            2 => BrowserSort.Size,
            _ => BrowserSort.Name
        };
    }

    private void OnSortDirectionClick(object sender, RoutedEventArgs e)
    {
        ViewModel.SortAscending = SortDirectionButton.IsChecked == true;
        SortDirectionButton.Content = ViewModel.SortAscending ? "升序" : "降序";
    }

    private void OnFileSelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_restoringSelection || ViewModel.IsUpdatingVisibleEntries)
        {
            return;
        }

        ViewModel.SetSelection(FilesList.SelectedItems.Cast<RemoteFileEntry>());
    }

    private void RestoreFileSelection()
    {
        _restoringSelection = true;
        try
        {
            FilesList.SelectedItems.Clear();
            foreach (var entry in ViewModel.VisibleEntries.Where(entry => ViewModel.IsPathSelected(entry.Path)))
            {
                FilesList.SelectedItems.Add(entry);
            }
        }
        finally
        {
            _restoringSelection = false;
        }

        UpdateSelectionCommands();
    }

    private async void OnFileDoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        if (ViewModel.SelectedEntry is { IsDirectory: true } entry)
        {
            await ViewModel.NavigateAsync(entry.Path);
        }
    }

    private void OnSelectAllClick(object sender, RoutedEventArgs e) => FilesList.SelectAll();

    private void OnClearSelectionClick(object sender, RoutedEventArgs e)
    {
        FilesList.SelectedItems.Clear();
        ViewModel.ClearSelection();
    }

    private async void OnCreateFileClick(object sender, RoutedEventArgs e) => await ShowCreateDialogAsync(false);
    private async void OnCreateDirectoryClick(object sender, RoutedEventArgs e) => await ShowCreateDialogAsync(true);

    private async Task ShowCreateDialogAsync(bool directory)
    {
        var nameBox = new TextBox { Header = directory ? "文件夹名称" : "文件名称", MaxLength = 255 };
        var dialog = new ContentDialog
        {
            Title = directory ? "新建文件夹" : "新建文件",
            Content = nameBox,
            PrimaryButtonText = "创建",
            CloseButtonText = "取消",
            DefaultButton = ContentDialogButton.Primary
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            await RunBusyAsync(() => ViewModel.CreateAsync(nameBox.Text, directory), "正在创建…");
        }
    }

    private async void OnMoveClick(object sender, RoutedEventArgs e) => await ShowTransferDialogAsync(false);
    private async void OnCopyClick(object sender, RoutedEventArgs e) => await ShowTransferDialogAsync(true);

    private async Task ShowTransferDialogAsync(bool copy)
    {
        var destination = new TextBox
        {
            Header = ViewModel.SelectionCount == 1 ? "目标相对路径" : "目标文件夹路径（根目录可留空）",
            PlaceholderText = ViewModel.SelectionCount == 1 ? "Documents/new-name.txt" : "Documents"
        };
        var overwrite = new CheckBox { Content = "覆盖已存在项目" };
        var panel = new StackPanel { Spacing = 12 };
        panel.Children.Add(destination);
        panel.Children.Add(overwrite);
        var dialog = new ContentDialog
        {
            Title = copy ? "复制所选项目" : "移动所选项目",
            Content = panel,
            PrimaryButtonText = copy ? "复制" : "移动",
            CloseButtonText = "取消",
            DefaultButton = ContentDialogButton.Primary
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            await RunBusyAsync(
                () => ViewModel.TransferSelectedAsync(destination.Text, copy, overwrite.IsChecked == true),
                copy ? "正在复制…" : "正在移动…");
        }
    }

    private async void OnDeleteClick(object sender, RoutedEventArgs e)
    {
        var dialog = new ContentDialog
        {
            Title = "永久删除所选项目？",
            Content = ViewModel.SelectionCount > 1
                ? "所选文件和文件夹将永久删除，文件夹内容也会一并删除。"
                : "该项目将从服务器永久删除。",
            PrimaryButtonText = $"删除 {ViewModel.SelectionCount} 项",
            CloseButtonText = "取消",
            DefaultButton = ContentDialogButton.Close
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            await RunBusyAsync(() => ViewModel.DeleteSelectedAsync(), "正在删除…");
        }
    }

    private async void OnUploadFilesClick(object sender, RoutedEventArgs e) => await PickAndUploadAsync(false);
    private async void OnUploadZipClick(object sender, RoutedEventArgs e) => await PickAndUploadAsync(true);

    private async Task PickAndUploadAsync(bool unzip)
    {
        var picker = new FileOpenPicker(AppWindow.Id)
        {
            Title = unzip ? "选择要上传并解压的 ZIP 文件" : "选择要上传的文件",
            CommitButtonText = "选择",
            SuggestedStartLocation = PickerLocationId.DocumentsLibrary,
            ViewMode = PickerViewMode.List
        };
        if (unzip)
        {
            picker.FileTypeFilter.Add(".zip");
        }

        var results = await picker.PickMultipleFilesAsync();
        if (results.Count == 0)
        {
            return;
        }

        var overwrite = new CheckBox { Content = unzip ? "覆盖解压目标中的同名项目" : "覆盖服务器上的同名文件" };
        var dialog = new ContentDialog
        {
            Title = unzip ? $"上传并解压 {results.Count} 个 ZIP？" : $"上传 {results.Count} 个文件？",
            Content = overwrite,
            PrimaryButtonText = "开始上传",
            CloseButtonText = "取消"
        };
        if (await ShowDialogAsync(dialog) != ContentDialogResult.Primary)
        {
            return;
        }

        try
        {
            await ViewModel.UploadFilesAsync(results.Select(result => result.Path).ToList(), unzip, overwrite.IsChecked == true);
        }
        catch (Exception exception)
        {
            ViewModel.HandleOperationError(exception);
        }
    }

    private async void OnDownloadClick(object sender, RoutedEventArgs e)
    {
        var selected = ViewModel.SelectedEntries;
        if (selected.Count == 0)
        {
            return;
        }

        IReadOnlyList<DownloadJob> jobs;
        if (selected.Count == 1)
        {
            var entry = selected[0];
            var picker = new FileSavePicker(AppWindow.Id)
            {
                Title = "保存下载文件",
                SuggestedFileName = DownloadName(entry),
                ShowOverwritePrompt = true
            };
            var result = await picker.PickSaveFileAsync();
            if (result is null)
            {
                return;
            }

            jobs = [new DownloadJob(entry, result.Path)];
        }
        else
        {
            var picker = new FolderPicker(AppWindow.Id)
            {
                SuggestedStartLocation = PickerLocationId.Downloads,
                CommitButtonText = "选择文件夹",
                ViewMode = PickerViewMode.List
            };
            var result = await picker.PickSingleFolderAsync();
            if (result is null)
            {
                return;
            }

            jobs = selected.Select(entry => new DownloadJob(entry, Path.Combine(result.Path, DownloadName(entry)))).ToList();
            var conflicts = jobs.Count(job => File.Exists(job.DestinationPath));
            if (conflicts > 0)
            {
                var confirm = new ContentDialog
                {
                    Title = "覆盖现有文件？",
                    Content = $"目标文件夹中已有 {conflicts} 个同名文件。继续会原子覆盖这些文件。",
                    PrimaryButtonText = "覆盖并下载",
                    CloseButtonText = "取消"
                };
                if (await ShowDialogAsync(confirm) != ContentDialogResult.Primary)
                {
                    return;
                }
            }
        }

        try
        {
            await ViewModel.DownloadFilesAsync(jobs);
        }
        catch (Exception exception)
        {
            ViewModel.HandleOperationError(exception);
        }
    }

    private async void OnTextEditClick(object sender, RoutedEventArgs e)
    {
        var entry = ViewModel.SelectedEntry;
        if (entry is null || entry.IsDirectory)
        {
            return;
        }

        TextContentResponse? response = null;
        await RunBusyAsync(async () => response = await ViewModel.LoadTextAsync(entry), "正在读取文本…");
        if (response is null)
        {
            return;
        }

        var editor = new TextBox
        {
            Text = response.Content,
            AcceptsReturn = true,
            TextWrapping = TextWrapping.NoWrap,
            FontFamily = new FontFamily("Consolas"),
            MinWidth = 760,
            MinHeight = 480
        };
        ScrollViewer.SetHorizontalScrollBarVisibility(editor, ScrollBarVisibility.Auto);
        ScrollViewer.SetVerticalScrollBarVisibility(editor, ScrollBarVisibility.Auto);
        var dialog = new ContentDialog
        {
            Title = $"编辑 {entry.Name}",
            Content = editor,
            PrimaryButtonText = "保存",
            CloseButtonText = "取消",
            DefaultButton = ContentDialogButton.Primary,
            MinWidth = 820,
            MaxWidth = 1100
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            await RunBusyAsync(() => ViewModel.SaveTextAsync(response.Path, editor.Text), "正在保存文本…");
        }
    }

    private async void OnHexEditClick(object sender, RoutedEventArgs e)
    {
        var entry = ViewModel.SelectedEntry;
        if (entry is null || entry.IsDirectory)
        {
            return;
        }

        BinaryChunkResponse? chunk = null;
        await RunBusyAsync(async () => chunk = await ViewModel.LoadBinaryChunkAsync(entry.Path, 0), "正在读取二进制分页…");
        if (chunk is null)
        {
            return;
        }

        var offsetBox = new NumberBox { Header = "页偏移", Value = 0, SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact };
        var pageText = new TextBlock { Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"] };
        var editor = new TextBox
        {
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            FontFamily = new FontFamily("Consolas"),
            MinWidth = 760,
            MinHeight = 420
        };
        var loadButton = new Button { Content = "载入分页" };
        var controls = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        controls.Children.Add(offsetBox);
        controls.Children.Add(loadButton);
        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(pageText);
        panel.Children.Add(controls);
        panel.Children.Add(editor);

        void RenderChunk()
        {
            offsetBox.Value = chunk.Offset;
            pageText.Text = $"偏移 {chunk.Offset:N0} · 本页 {chunk.DataBase64.Length:N0} 字节 · 文件 {chunk.FileSize:N0} 字节 · SHA-256 {chunk.Sha256}";
            editor.Text = FormatHex(chunk.DataBase64);
        }

        RenderChunk();
        loadButton.Click += async (_, _) =>
        {
            try
            {
                var offset = offsetBox.Value < 0 || double.IsNaN(offsetBox.Value) ? 0UL : (ulong)offsetBox.Value;
                chunk = await ViewModel.LoadBinaryChunkAsync(entry.Path, offset);
                RenderChunk();
            }
            catch (Exception exception)
            {
                ViewModel.HandleOperationError(exception);
            }
        };

        byte[]? parsed = null;
        var dialog = new ContentDialog
        {
            Title = $"十六进制编辑 · {entry.Name}",
            Content = panel,
            PrimaryButtonText = "等长保存本页",
            CloseButtonText = "取消",
            MinWidth = 820,
            MaxWidth = 1100
        };
        dialog.PrimaryButtonClick += (_, args) =>
        {
            try
            {
                parsed = ParseHex(editor.Text);
                if (parsed.Length != chunk.DataBase64.Length)
                {
                    throw new FormatException($"必须保持本页长度 {chunk.DataBase64.Length} 字节，不能插入或删除数据。");
                }
            }
            catch (FormatException exception)
            {
                args.Cancel = true;
                pageText.Text = exception.Message;
            }
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary && parsed is not null)
        {
            await RunBusyAsync(async () => chunk = await ViewModel.SaveBinaryChunkAsync(chunk, parsed), "正在校验并保存分页…");
        }
    }

    private async void OnPreviewClick(object sender, RoutedEventArgs e)
    {
        var entry = ViewModel.SelectedEntry;
        if (entry is null || !entry.CanPreviewMedia)
        {
            return;
        }

        DownloadedFile? downloaded = null;
        await RunBusyAsync(async () => downloaded = await ViewModel.PreparePreviewAsync(entry), "正在准备媒体预览…");
        if (downloaded is null)
        {
            return;
        }

        MediaPlayer? player = null;
        try
        {
            // ActualWidth/ActualHeight are device-independent pixels. Keeping the minimums small
            // is essential at 175–200% display scaling where a 1280×820 window can be ~640×410 DIPs.
            var previewWidth = Math.Min(1040, Math.Max(320, RootGrid.ActualWidth - 64));
            var previewHeight = Math.Min(620, Math.Max(180, RootGrid.ActualHeight - 180));
            var dialog = new ContentDialog
            {
                Title = entry.Name,
                CloseButtonText = "关闭",
                MinWidth = previewWidth + 40,
                MaxWidth = previewWidth + 64
            };
            dialog.Resources["ContentDialogMaxWidth"] = previewWidth + 64;
            if (entry.IsPreviewableImage)
            {
                var file = await StorageFile.GetFileFromPathAsync(downloaded.Path);
                var bitmap = new BitmapImage();
                uint sourceWidth;
                uint sourceHeight;
                using (var stream = await file.OpenReadAsync())
                {
                    var decoder = await BitmapDecoder.CreateAsync(stream);
                    sourceWidth = decoder.OrientedPixelWidth;
                    sourceHeight = decoder.OrientedPixelHeight;
                    ConfigurePreviewDecodeBounds(bitmap, decoder.PixelWidth, decoder.PixelHeight);
                    stream.Seek(0);
                    await bitmap.SetSourceAsync(stream);
                }

                dialog.Content = CreateImagePreview(bitmap, sourceWidth, sourceHeight, previewWidth, previewHeight);
            }
            else
            {
                var file = await StorageFile.GetFileFromPathAsync(downloaded.Path);
                player = new MediaPlayer { Source = MediaSource.CreateFromStorageFile(file) };
                var element = new MediaPlayerElement
                {
                    AreTransportControlsEnabled = true,
                    AutoPlay = true,
                    Stretch = Stretch.Uniform,
                    Width = entry.IsAudio ? Math.Min(720, previewWidth) : previewWidth,
                    Height = entry.IsAudio
                        ? Math.Min(144, Math.Max(96, previewHeight))
                        : Math.Min(previewHeight, previewWidth * 9 / 16),
                    HorizontalAlignment = HorizontalAlignment.Center
                };
                element.SetMediaPlayer(player);
                dialog.Content = element;
            }

            await ShowDialogAsync(dialog);
        }
        catch (Exception exception)
        {
            ViewModel.HandleOperationError(exception);
        }
        finally
        {
            if (player is not null)
            {
                player.Pause();
                player.Source = null;
                player.Dispose();
            }

            TryDeletePreview(downloaded.Path);
        }
    }

    private static StackPanel CreateImagePreview(
        BitmapImage bitmap,
        uint sourceWidth,
        uint sourceHeight,
        double viewportWidth,
        double viewportHeight)
    {
        var fitted = PreviewLayout.Fit(Math.Max(1, sourceWidth), Math.Max(1, sourceHeight), viewportWidth, viewportHeight);
        var image = new Image
        {
            Source = bitmap,
            Stretch = Stretch.Uniform,
            Width = fitted.Width,
            Height = fitted.Height
        };
        var scroll = new ScrollViewer
        {
            Content = image,
            Width = viewportWidth,
            Height = viewportHeight,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalContentAlignment = HorizontalAlignment.Center,
            VerticalContentAlignment = VerticalAlignment.Center,
            ZoomMode = ZoomMode.Enabled,
            MinZoomFactor = 0.25f,
            MaxZoomFactor = 4f
        };
        var slider = new Slider
        {
            Minimum = 0.25,
            Maximum = 4,
            Value = 1,
            StepFrequency = 0.05,
            MinWidth = 280
        };
        var percentage = new TextBlock
        {
            Text = "100%",
            VerticalAlignment = VerticalAlignment.Center,
            MinWidth = 52,
            TextAlignment = TextAlignment.Right
        };
        var reset = new Button { Content = "适应窗口", MinWidth = 116 };
        var synchronizing = false;

        slider.ValueChanged += (_, args) =>
        {
            percentage.Text = $"{args.NewValue:P0}";
            if (synchronizing || !scroll.IsLoaded || scroll.ViewportWidth <= 0 || scroll.ViewportHeight <= 0)
            {
                return;
            }

            var targetZoom = (float)args.NewValue;
            var offsets = PreviewLayout.PreserveCenter(
                fitted.Width,
                fitted.Height,
                scroll.ViewportWidth,
                scroll.ViewportHeight,
                scroll.HorizontalOffset,
                scroll.VerticalOffset,
                scroll.ZoomFactor,
                targetZoom);
            _ = scroll.ChangeView(offsets.Horizontal, offsets.Vertical, targetZoom, true);
        };
        scroll.ViewChanged += (_, _) =>
        {
            if (Math.Abs(slider.Value - scroll.ZoomFactor) < 0.001)
            {
                return;
            }

            synchronizing = true;
            slider.Value = scroll.ZoomFactor;
            percentage.Text = $"{scroll.ZoomFactor:P0}";
            synchronizing = false;
        };
        reset.Click += (_, _) =>
        {
            synchronizing = true;
            slider.Value = 1;
            percentage.Text = "100%";
            synchronizing = false;
            _ = scroll.ChangeView(0, 0, 1, true);
        };

        var controls = new Grid { ColumnSpacing = 10 };
        controls.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        controls.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        controls.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(slider, 0);
        Grid.SetColumn(percentage, 1);
        Grid.SetColumn(reset, 2);
        controls.Children.Add(slider);
        controls.Children.Add(percentage);
        controls.Children.Add(reset);

        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(controls);
        panel.Children.Add(scroll);
        return panel;
    }

    private static void ConfigurePreviewDecodeBounds(BitmapImage bitmap, uint pixelWidth, uint pixelHeight)
    {
        if (pixelWidth == 0 || pixelHeight == 0)
        {
            return;
        }

        var pixels = (double)pixelWidth * pixelHeight;
        var scale = Math.Min(
            1,
            Math.Min(
                MaxDecodedPreviewDimension / Math.Max(pixelWidth, pixelHeight),
                Math.Sqrt(MaxDecodedPreviewPixels / pixels)));
        if (scale >= 1)
        {
            return;
        }

        // Decode to a bounded backing surface instead of allocating the full raster for a
        // compressed image with extreme dimensions. The original aspect ratio is preserved.
        bitmap.DecodePixelWidth = Math.Max(1, (int)Math.Floor(pixelWidth * scale));
        bitmap.DecodePixelHeight = Math.Max(1, (int)Math.Floor(pixelHeight * scale));
    }

    private static void TryDeletePreview(string path)
    {
        try
        {
            File.Delete(path);
        }
        catch (IOException)
        {
            // The OS temporary folder can be reclaimed later; cleanup must not crash the UI.
        }
        catch (UnauthorizedAccessException)
        {
            // The OS temporary folder can be reclaimed later; cleanup must not crash the UI.
        }
    }

    private async void OnClearHistoryClick(object sender, RoutedEventArgs e)
    {
        var dialog = new ContentDialog
        {
            Title = "清空传输记录？",
            Content = "只会删除本机非敏感历史，不会删除服务器文件。",
            PrimaryButtonText = "清空",
            CloseButtonText = "取消"
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            await RunBusyAsync(() => ViewModel.ClearTransferHistoryAsync(), "正在清理记录…");
        }
    }

    private void OnAccountClick(object sender, RoutedEventArgs e)
    {
        var flyout = new MenuFlyout();
        var changeEmail = new MenuFlyoutItem { Text = "修改邮箱" };
        changeEmail.Click += async (_, _) => await ShowChangeEmailDialogAsync();
        var logout = new MenuFlyoutItem { Text = "退出登录" };
        logout.Click += async (_, _) => await RunBusyAsync(() => ViewModel.LogoutAsync(), "正在退出…");
        var logoutAll = new MenuFlyoutItem { Text = "退出所有设备" };
        logoutAll.Click += async (_, _) => await ConfirmLogoutAllAsync();
        var delete = new MenuFlyoutItem { Text = "永久删除账户" };
        delete.Click += async (_, _) => await ShowDeleteAccountDialogAsync();
        flyout.Items.Add(changeEmail);
        flyout.Items.Add(logout);
        flyout.Items.Add(logoutAll);
        flyout.Items.Add(new MenuFlyoutSeparator());
        flyout.Items.Add(delete);
        flyout.ShowAt((FrameworkElement)sender);
    }

    private async Task ConfirmLogoutAllAsync()
    {
        var dialog = new ContentDialog
        {
            Title = "退出所有设备？",
            Content = "该账户的所有 Access Token 和 Refresh Token 都会失效。",
            PrimaryButtonText = "退出所有设备",
            CloseButtonText = "取消"
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            await RunBusyAsync(() => ViewModel.LogoutAllAsync(), "正在撤销会话…");
        }
    }

    private async Task ShowChangeEmailDialogAsync()
    {
        var email = new TextBox { Header = "新邮箱", MaxLength = 254 };
        var password = new PasswordBox { Header = "当前密码", PasswordRevealMode = PasswordRevealMode.Peek };
        var code = new TextBox { Header = "6 位验证码", MaxLength = 6 };
        code.BeforeTextChanging += OnVerificationCodeBeforeChanging;
        var send = new Button { Content = "发送验证码" };
        var status = new TextBlock { TextWrapping = TextWrapping.Wrap };
        ChallengeResponse? challenge = null;
        send.Click += async (_, _) =>
        {
            try
            {
                challenge = await ViewModel.RequestEmailChangeAsync(email.Text, password.Password);
                password.Password = string.Empty;
                status.Text = challenge.Message;
            }
            catch (Exception exception)
            {
                ViewModel.HandleOperationError(exception);
            }
        };
        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(email);
        panel.Children.Add(password);
        panel.Children.Add(send);
        panel.Children.Add(code);
        panel.Children.Add(status);
        var dialog = new ContentDialog
        {
            Title = "修改邮箱",
            Content = panel,
            PrimaryButtonText = "验证并修改",
            CloseButtonText = "取消"
        };
        if (await ShowDialogAsync(dialog) == ContentDialogResult.Primary)
        {
            if (challenge is null)
            {
                ShowInfo("请先发送验证码。", InfoBarSeverity.Warning);
                return;
            }

            await RunBusyAsync(() => ViewModel.ChangeEmailAsync(challenge.ChallengeId, code.Text), "正在修改邮箱…");
        }
    }

    private async Task ShowDeleteAccountDialogAsync()
    {
        var email = new TextBox { Header = "输入当前账户邮箱以确认", MaxLength = 254 };
        var password = new PasswordBox { Header = "当前密码", PasswordRevealMode = PasswordRevealMode.Peek };
        var warning = new TextBlock
        {
            Text = "该操作不可恢复：服务器中的全部文件、会话和账户记录都会被删除。",
            TextWrapping = TextWrapping.Wrap
        };
        var panel = new StackPanel { Spacing = 10 };
        panel.Children.Add(warning);
        panel.Children.Add(email);
        panel.Children.Add(password);
        var dialog = new ContentDialog
        {
            Title = "永久删除账户",
            Content = panel,
            PrimaryButtonText = "永久删除",
            CloseButtonText = "取消",
            DefaultButton = ContentDialogButton.Close
        };
        if (await ShowDialogAsync(dialog) != ContentDialogResult.Primary)
        {
            return;
        }

        if (!string.Equals(email.Text.Trim(), ViewModel.SessionEmail, StringComparison.OrdinalIgnoreCase))
        {
            ShowInfo("确认邮箱与当前账户不一致。", InfoBarSeverity.Warning);
            return;
        }

        await RunBusyAsync(async () =>
        {
            var response = await ViewModel.DeleteAccountAsync(password.Password);
            ShowInfo(response.Message, InfoBarSeverity.Success);
        }, "正在永久删除账户和存储…");
    }

    private static string DownloadName(RemoteFileEntry entry) => entry.IsDirectory ? $"{entry.Name}.zip" : entry.Name;

    private static string FormatHex(byte[] data)
    {
        var builder = new StringBuilder(data.Length * 3 + data.Length / 16);
        for (var index = 0; index < data.Length; index++)
        {
            if (index > 0)
            {
                builder.Append(index % 16 == 0 ? Environment.NewLine : ' ');
            }

            builder.Append(data[index].ToString("X2", System.Globalization.CultureInfo.InvariantCulture));
        }

        return builder.ToString();
    }

    private static byte[] ParseHex(string value)
    {
        var digits = value.Where(character => !char.IsWhiteSpace(character)).ToArray();
        if (digits.Length % 2 != 0 || digits.Any(character => !Uri.IsHexDigit(character)))
        {
            throw new FormatException("十六进制内容只能包含 0–9、A–F 和空白，且每个字节必须有两位。");
        }

        var result = new byte[digits.Length / 2];
        for (var index = 0; index < result.Length; index++)
        {
            result[index] = Convert.ToByte(new string(digits, index * 2, 2), 16);
        }

        return result;
    }

    private enum AuthMode
    {
        Login,
        Register,
        PasswordReset
    }
}
