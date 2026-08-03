using System.Diagnostics;
using System.IO.Compression;
using System.Net;
using System.Net.Http.Headers;
using System.Net.Sockets;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;
using NasClientWindows.Core;
using NasClientWindows.Models;
using NasClientWindows.Serialization;

namespace NasClientWindows.Services;

/// <summary>
/// Owns the server address, DPAPI-protected session, refresh-token serialization and bounded
/// HTTP response handling. File bodies are streamed and never buffered as JSON.
/// </summary>
public sealed partial class NasApiClient : IDisposable
{
    private const int MaxJsonResponseBytes = 2 * 1024 * 1024;
    private const int MaxErrorResponseBytes = 64 * 1024;
    private static readonly TimeSpan JsonTimeout = TimeSpan.FromSeconds(30);
    private static readonly TimeSpan TransferTimeout = TimeSpan.FromHours(1);
    private readonly object _sync = new();
    private readonly SemaphoreSlim _refreshGate = new(1, 1);
    private readonly SecureCredentialStore _credentialStore;
    private readonly HttpClient _httpClient;
    private ServerAddress _address;
    private SessionCredential? _credential;
    private long _generation;
    private bool _disposed;

    public NasApiClient(ServerAddress address, SecureCredentialStore credentialStore)
    {
        _address = address;
        _credentialStore = credentialStore;
        var handler = new SocketsHttpHandler
        {
            AllowAutoRedirect = false,
            UseCookies = false,
            AutomaticDecompression = DecompressionMethods.GZip | DecompressionMethods.Deflate,
            ConnectTimeout = TimeSpan.FromSeconds(15),
            PooledConnectionIdleTimeout = TimeSpan.FromMinutes(2),
            PooledConnectionLifetime = TimeSpan.FromMinutes(10),
            MaxConnectionsPerServer = 6
        };
        _httpClient = new HttpClient(handler, true)
        {
            Timeout = Timeout.InfiniteTimeSpan
        };
        _httpClient.DefaultRequestHeaders.UserAgent.ParseAdd("NasClientWindows/2.0.1");
    }

    public ServerAddress CurrentAddress
    {
        get
        {
            lock (_sync)
            {
                return _address;
            }
        }
    }

    public SessionCredential? CurrentCredential
    {
        get
        {
            lock (_sync)
            {
                return _credential;
            }
        }
    }

    public void Configure(ServerAddress address)
    {
        ArgumentNullException.ThrowIfNull(address);
        lock (_sync)
        {
            if (_address == address)
            {
                return;
            }

            _address = address;
            _credential = null;
            _generation++;
        }
    }

    public async Task<SessionCredential?> RestoreSessionAsync(CancellationToken cancellationToken = default)
    {
        var snapshot = CaptureSnapshot();
        var restored = await _credentialStore.LoadAsync(snapshot.Address.DisplayValue, cancellationToken).ConfigureAwait(false);
        lock (_sync)
        {
            if (_generation != snapshot.Generation)
            {
                return null;
            }

            _credential = restored;
            return restored;
        }
    }

    public Task<ChallengeResponse> RequestRegistrationCodeAsync(string email, CancellationToken cancellationToken = default) =>
        SendPublicJsonAsync(
            HttpMethod.Post,
            "api/auth/register/code",
            new EmailCodeRequest(email),
            AppJsonContext.Default.EmailCodeRequest,
            AppJsonContext.Default.ChallengeResponse,
            cancellationToken);

    public async Task<SessionCredential> RegisterAsync(RegisterRequest request, CancellationToken cancellationToken = default)
    {
        var snapshot = CaptureSnapshot();
        var response = await SendPublicJsonAsync(
            HttpMethod.Post,
            "api/auth/register",
            request,
            AppJsonContext.Default.RegisterRequest,
            AppJsonContext.Default.AuthResponse,
            cancellationToken).ConfigureAwait(false);
        return await PersistAsync(response, cancellationToken, snapshot.Generation).ConfigureAwait(false);
    }

    public Task<ChallengeResponse> BeginLoginAsync(string email, string password, CancellationToken cancellationToken = default) =>
        SendPublicJsonAsync(
            HttpMethod.Post,
            "api/auth/login",
            new LoginRequest(email, password),
            AppJsonContext.Default.LoginRequest,
            AppJsonContext.Default.ChallengeResponse,
            cancellationToken);

    public async Task<SessionCredential> VerifyLoginAsync(Guid challengeId, string code, CancellationToken cancellationToken = default)
    {
        var snapshot = CaptureSnapshot();
        var response = await SendPublicJsonAsync(
            HttpMethod.Post,
            "api/auth/login/verify",
            new VerificationRequest(challengeId, code),
            AppJsonContext.Default.VerificationRequest,
            AppJsonContext.Default.AuthResponse,
            cancellationToken).ConfigureAwait(false);
        return await PersistAsync(response, cancellationToken, snapshot.Generation).ConfigureAwait(false);
    }

    public Task<ChallengeResponse> RequestPasswordResetCodeAsync(string email, CancellationToken cancellationToken = default) =>
        SendPublicJsonAsync(
            HttpMethod.Post,
            "api/auth/password/forgot",
            new EmailCodeRequest(email),
            AppJsonContext.Default.EmailCodeRequest,
            AppJsonContext.Default.ChallengeResponse,
            cancellationToken);

    public Task<MessageResponse> ResetPasswordAsync(ResetPasswordRequest request, CancellationToken cancellationToken = default) =>
        SendPublicJsonAsync(
            HttpMethod.Post,
            "api/auth/password/reset",
            request,
            AppJsonContext.Default.ResetPasswordRequest,
            AppJsonContext.Default.MessageResponse,
            cancellationToken);

    public Task<ChallengeResponse> RequestEmailChangeAsync(string newEmail, string currentPassword, CancellationToken cancellationToken = default) =>
        SendAuthenticatedJsonAsync(
            HttpMethod.Post,
            "api/auth/email/change/code",
            new RequestEmailChangeCode(newEmail, currentPassword),
            AppJsonContext.Default.RequestEmailChangeCode,
            AppJsonContext.Default.ChallengeResponse,
            cancellationToken);

    public async Task<SessionCredential> ChangeEmailAsync(Guid challengeId, string code, CancellationToken cancellationToken = default)
    {
        var snapshot = CaptureSnapshot();
        var response = await SendAuthenticatedJsonAsync(
            HttpMethod.Post,
            "api/auth/email/change",
            new VerificationRequest(challengeId, code),
            AppJsonContext.Default.VerificationRequest,
            AppJsonContext.Default.AuthResponse,
            cancellationToken).ConfigureAwait(false);
        return await PersistAsync(response, cancellationToken, snapshot.Generation).ConfigureAwait(false);
    }

    public async Task LogoutAsync(CancellationToken cancellationToken = default)
    {
        var credential = CurrentCredential;
        if (credential is not null)
        {
            try
            {
                _ = await SendAuthenticatedJsonAsync(
                    HttpMethod.Post,
                    "api/auth/logout",
                    new RefreshRequest(credential.RefreshToken),
                    AppJsonContext.Default.RefreshRequest,
                    AppJsonContext.Default.MessageResponse,
                    cancellationToken).ConfigureAwait(false);
            }
            catch (ApiException)
            {
                // Local logout must still complete if the server is unavailable.
            }
        }

        await ClearCredentialAsync(cancellationToken).ConfigureAwait(false);
    }

    public async Task LogoutAllAsync(CancellationToken cancellationToken = default)
    {
        _ = await SendAuthenticatedJsonAsync(
            HttpMethod.Post,
            "api/auth/logout-all",
            new EmptyRequest(),
            AppJsonContext.Default.EmptyRequest,
            AppJsonContext.Default.MessageResponse,
            cancellationToken).ConfigureAwait(false);
        await ClearCredentialAsync(cancellationToken).ConfigureAwait(false);
    }

    public async Task<MessageResponse> DeleteAccountAsync(string password, CancellationToken cancellationToken = default)
    {
        var response = await SendAuthenticatedJsonAsync(
            HttpMethod.Delete,
            "api/auth/account",
            new DeleteAccountRequest(password),
            AppJsonContext.Default.DeleteAccountRequest,
            AppJsonContext.Default.MessageResponse,
            cancellationToken,
            TimeSpan.FromHours(1)).ConfigureAwait(false);
        await ClearCredentialAsync(cancellationToken).ConfigureAwait(false);
        return response;
    }

    public Task<FileListResponse> ListAsync(string path, CancellationToken cancellationToken = default) =>
        SendAuthenticatedAsync(
            HttpMethod.Get,
            "api/files/list",
            string.IsNullOrEmpty(path) ? null : new Dictionary<string, string?> { ["path"] = path },
            AppJsonContext.Default.FileListResponse,
            cancellationToken);

    public Task<MessageResponse> CreateDirectoryAsync(string path, CancellationToken cancellationToken = default) =>
        SendAuthenticatedJsonAsync(HttpMethod.Post, "api/files/mkdir", new PathRequest(path), AppJsonContext.Default.PathRequest, AppJsonContext.Default.MessageResponse, cancellationToken);

    public Task<MessageResponse> CreateFileAsync(string path, CancellationToken cancellationToken = default) =>
        SendAuthenticatedJsonAsync(HttpMethod.Post, "api/files/new-file", new PathRequest(path), AppJsonContext.Default.PathRequest, AppJsonContext.Default.MessageResponse, cancellationToken);

    public Task<MessageResponse> MoveAsync(string source, string destination, bool overwrite, CancellationToken cancellationToken = default) =>
        SendAuthenticatedJsonAsync(HttpMethod.Post, "api/files/move", new TransferRequest(source, destination, overwrite), AppJsonContext.Default.TransferRequest, AppJsonContext.Default.MessageResponse, cancellationToken);

    public Task<MessageResponse> CopyAsync(string source, string destination, bool overwrite, CancellationToken cancellationToken = default) =>
        SendAuthenticatedJsonAsync(HttpMethod.Post, "api/files/copy", new TransferRequest(source, destination, overwrite), AppJsonContext.Default.TransferRequest, AppJsonContext.Default.MessageResponse, cancellationToken);

    public Task<MessageResponse> DeleteAsync(string path, bool recursive, CancellationToken cancellationToken = default) =>
        SendAuthenticatedAsync(
            HttpMethod.Delete,
            "api/files/delete",
            new Dictionary<string, string?> { ["path"] = path, ["recursive"] = recursive ? "true" : "false" },
            AppJsonContext.Default.MessageResponse,
            cancellationToken);

    public Task<TextContentResponse> ReadTextAsync(string path, CancellationToken cancellationToken = default) =>
        SendAuthenticatedAsync(HttpMethod.Get, "api/files/text", new Dictionary<string, string?> { ["path"] = path }, AppJsonContext.Default.TextContentResponse, cancellationToken);

    public Task<UploadResponse> SaveTextAsync(string path, string content, CancellationToken cancellationToken = default) =>
        SendAuthenticatedJsonAsync(HttpMethod.Post, "api/files/text", new SaveTextRequest(path, content), AppJsonContext.Default.SaveTextRequest, AppJsonContext.Default.UploadResponse, cancellationToken);

    public Task<BinaryChunkResponse> ReadBinaryChunkAsync(string path, ulong offset, int length = 4096, CancellationToken cancellationToken = default) =>
        SendAuthenticatedAsync(
            HttpMethod.Get,
            "api/files/binary",
            new Dictionary<string, string?>
            {
                ["path"] = path,
                ["offset"] = offset.ToString(System.Globalization.CultureInfo.InvariantCulture),
                ["length"] = length.ToString(System.Globalization.CultureInfo.InvariantCulture)
            },
            AppJsonContext.Default.BinaryChunkResponse,
            cancellationToken);

    public Task<BinaryChunkResponse> SaveBinaryChunkAsync(BinaryChunkResponse chunk, byte[] data, CancellationToken cancellationToken = default) =>
        SendAuthenticatedJsonAsync(
            HttpMethod.Post,
            "api/files/binary",
            new SaveBinaryChunkRequest(chunk.Path, chunk.Offset, chunk.Sha256, data),
            AppJsonContext.Default.SaveBinaryChunkRequest,
            AppJsonContext.Default.BinaryChunkResponse,
            cancellationToken);

    public async Task<UploadResponse> UploadAsync(
        string localPath,
        string remotePath,
        bool overwrite,
        bool unzip,
        IProgress<TransferProgressSample>? progress,
        CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(localPath);
        var endpoint = unzip ? "api/files/upload-zip" : "api/files/upload";
        var method = unzip ? HttpMethod.Post : HttpMethod.Put;
        var query = new Dictionary<string, string?>
        {
            ["path"] = remotePath,
            ["overwrite"] = overwrite ? "true" : "false"
        };

        var responseBytes = await SendAuthenticatedRawAsync(
            (address, token) =>
            {
                var request = CreateRequest(method, address, endpoint, query, token);
                request.Content = new ProgressFileContent(localPath, progress);
                request.Content.Headers.ContentType = new MediaTypeHeaderValue("application/octet-stream");
                return request;
            },
            cancellationToken,
            TransferTimeout).ConfigureAwait(false);

        if (unzip)
        {
            var zip = Deserialize(responseBytes, AppJsonContext.Default.UploadZipResponse);
            return new UploadResponse(zip.Path, zip.TotalBytes);
        }

        return Deserialize(responseBytes, AppJsonContext.Default.UploadResponse);
    }

    public async Task<DownloadedFile> DownloadAsync(
        string remotePath,
        IProgress<TransferProgressSample>? progress,
        CancellationToken cancellationToken = default)
    {
        using var transferSource = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        transferSource.CancelAfter(TransferTimeout);
        var transferToken = transferSource.Token;
        var requestSnapshot = CaptureSnapshot();
        var ticket = await SendAuthenticatedAsync(
            HttpMethod.Post,
            "api/files/download-ticket",
            new Dictionary<string, string?> { ["path"] = remotePath },
            AppJsonContext.Default.DownloadTicketResponse,
            transferToken).ConfigureAwait(false);
        var snapshot = CaptureSnapshot();
        if (snapshot.Generation != requestSnapshot.Generation || snapshot.Address != requestSnapshot.Address)
        {
            throw new ApiException(ApiErrorKind.InvalidResponse, "服务器地址已更改，下载已取消。");
        }

        var url = requestSnapshot.Address.Endpoint(
            "api/files/download-by-ticket",
            new Dictionary<string, string?> { ["ticket"] = ticket.Ticket });
        using var request = new HttpRequestMessage(HttpMethod.Get, url);
        request.Headers.Accept.Add(new MediaTypeWithQualityHeaderValue("application/octet-stream"));

        HttpResponseMessage response;
        try
        {
            response = await _httpClient.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, transferToken).ConfigureAwait(false);
        }
        catch (Exception exception) when (exception is HttpRequestException or TaskCanceledException or IOException)
        {
            throw TransportException(exception, transferToken);
        }

        using (response)
        {
            await EnsureSuccessAsync(response, false, transferToken).ConfigureAwait(false);
            var total = response.Content.Headers.ContentLength;
            var directory = Path.Combine(AppDataPaths.TemporaryFolder, "Downloads");
            Directory.CreateDirectory(directory);
            var extension = Path.GetExtension(remotePath).TrimStart('.');
            var safeExtension = extension.Length is > 0 and <= 16 && extension.All(char.IsAsciiLetterOrDigit)
                ? $".{extension}"
                : string.Empty;
            var temporaryPath = Path.Combine(directory, $"{Guid.NewGuid():N}{safeExtension}");
            var stopwatch = Stopwatch.StartNew();
            var nextReport = TimeSpan.FromMilliseconds(200);
            long written = 0;
            progress?.Report(new TransferProgressSample(0, total, 0));

            try
            {
                await using var input = await response.Content.ReadAsStreamAsync(transferToken).ConfigureAwait(false);
                await using var output = new FileStream(
                    temporaryPath,
                    FileMode.CreateNew,
                    FileAccess.Write,
                    FileShare.None,
                    128 * 1024,
                    FileOptions.Asynchronous | FileOptions.SequentialScan);
                var buffer = System.Buffers.ArrayPool<byte>.Shared.Rent(128 * 1024);
                try
                {
                    int read;
                    while ((read = await input.ReadAsync(buffer.AsMemory(0, buffer.Length), transferToken).ConfigureAwait(false)) != 0)
                    {
                        await output.WriteAsync(buffer.AsMemory(0, read), transferToken).ConfigureAwait(false);
                        written += read;
                        if (stopwatch.Elapsed >= nextReport)
                        {
                            progress?.Report(new TransferProgressSample(written, total, stopwatch.ElapsedTicks));
                            nextReport = stopwatch.Elapsed + TimeSpan.FromMilliseconds(200);
                        }
                    }
                }
                finally
                {
                    System.Buffers.ArrayPool<byte>.Shared.Return(buffer);
                }

                await output.FlushAsync(transferToken).ConfigureAwait(false);
                progress?.Report(new TransferProgressSample(written, total, stopwatch.ElapsedTicks));
                if (total is >= 0 && written != total.Value)
                {
                    throw new ApiException(ApiErrorKind.InvalidDownload, "下载长度与服务器声明不一致。");
                }

                return new DownloadedFile(temporaryPath, written, response.Content.Headers.ContentType?.MediaType);
            }
            catch
            {
                File.Delete(temporaryPath);
                throw;
            }
        }
    }

    private async Task<TResponse> SendPublicJsonAsync<TBody, TResponse>(
        HttpMethod method,
        string path,
        TBody body,
        JsonTypeInfo<TBody> bodyType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken,
        TimeSpan? timeout = null)
    {
        var snapshot = CaptureSnapshot();
        return await SendPublicJsonAtAddressAsync(
            snapshot.Address,
            method,
            path,
            body,
            bodyType,
            responseType,
            cancellationToken,
            timeout).ConfigureAwait(false);
    }

    private async Task<TResponse> SendPublicJsonAtAddressAsync<TBody, TResponse>(
        ServerAddress address,
        HttpMethod method,
        string path,
        TBody body,
        JsonTypeInfo<TBody> bodyType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken,
        TimeSpan? timeout = null)
    {
        var bytes = JsonSerializer.SerializeToUtf8Bytes(body, bodyType);
        using var request = CreateJsonRequest(method, address.Endpoint(path), bytes, null);
        using var response = await SendHttpAsync(request, timeout ?? JsonTimeout, cancellationToken).ConfigureAwait(false);
        var responseBytes = await ReadResponseAsync(response, false, cancellationToken).ConfigureAwait(false);
        return Deserialize(responseBytes, responseType);
    }

    private async Task<TResponse> SendAuthenticatedJsonAsync<TBody, TResponse>(
        HttpMethod method,
        string path,
        TBody body,
        JsonTypeInfo<TBody> bodyType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken,
        TimeSpan? timeout = null)
    {
        var bytes = JsonSerializer.SerializeToUtf8Bytes(body, bodyType);
        var responseBytes = await SendAuthenticatedRawAsync(
            (address, token) => CreateJsonRequest(method, address.Endpoint(path), bytes, token),
            cancellationToken,
            timeout ?? JsonTimeout).ConfigureAwait(false);
        return Deserialize(responseBytes, responseType);
    }

    private async Task<TResponse> SendAuthenticatedAsync<TResponse>(
        HttpMethod method,
        string path,
        IReadOnlyDictionary<string, string?>? query,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken)
    {
        var bytes = await SendAuthenticatedRawAsync(
            (address, token) => CreateRequest(method, address, path, query, token),
            cancellationToken).ConfigureAwait(false);
        return Deserialize(bytes, responseType);
    }

    private async Task<byte[]> SendAuthenticatedRawAsync(
        Func<ServerAddress, string, HttpRequestMessage> requestFactory,
        CancellationToken cancellationToken,
        TimeSpan? timeout = null)
    {
        var snapshot = await GetAuthenticatedSnapshotAsync(cancellationToken).ConfigureAwait(false);
        var token = snapshot.Credential!.AccessToken;
        using var firstRequest = requestFactory(snapshot.Address, token);
        using var firstResponse = await SendHttpAsync(firstRequest, timeout ?? JsonTimeout, cancellationToken).ConfigureAwait(false);
        if (firstResponse.StatusCode != HttpStatusCode.Unauthorized)
        {
            return await ReadResponseAsync(firstResponse, true, cancellationToken).ConfigureAwait(false);
        }

        await RefreshCredentialAsync(token, cancellationToken).ConfigureAwait(false);
        var refreshed = CaptureSnapshot();
        if (refreshed.Generation != snapshot.Generation || refreshed.Address != snapshot.Address)
        {
            throw new ApiException(ApiErrorKind.InvalidResponse, "服务器地址已更改，请重新操作。");
        }

        var refreshedToken = refreshed.Credential?.AccessToken
            ?? throw new ApiException(ApiErrorKind.NoSession, "登录已过期，请重新登录。");
        using var retryRequest = requestFactory(refreshed.Address, refreshedToken);
        using var retryResponse = await SendHttpAsync(retryRequest, timeout ?? JsonTimeout, cancellationToken).ConfigureAwait(false);
        return await ReadResponseAsync(retryResponse, true, cancellationToken).ConfigureAwait(false);
    }

    private static HttpRequestMessage CreateRequest(
        HttpMethod method,
        ServerAddress address,
        string path,
        IReadOnlyDictionary<string, string?>? query,
        string accessToken)
    {
        var url = address.Endpoint(path, query);
        var request = new HttpRequestMessage(method, url);
        request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", accessToken);
        request.Headers.Accept.Add(new MediaTypeWithQualityHeaderValue("application/json"));
        return request;
    }

    private static HttpRequestMessage CreateJsonRequest(HttpMethod method, Uri url, byte[] body, string? accessToken)
    {
        var request = new HttpRequestMessage(method, url);
        if (accessToken is not null)
        {
            request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", accessToken);
        }

        request.Headers.Accept.Add(new MediaTypeWithQualityHeaderValue("application/json"));
        request.Content = new ByteArrayContent(body);
        request.Content.Headers.ContentType = new MediaTypeHeaderValue("application/json") { CharSet = "utf-8" };
        return request;
    }

    private async Task<HttpResponseMessage> SendHttpAsync(
        HttpRequestMessage request,
        TimeSpan timeout,
        CancellationToken cancellationToken)
    {
        using var timeoutSource = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        timeoutSource.CancelAfter(timeout);
        try
        {
            return await _httpClient.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, timeoutSource.Token).ConfigureAwait(false);
        }
        catch (Exception exception) when (exception is HttpRequestException or TaskCanceledException or IOException)
        {
            throw TransportException(exception, cancellationToken);
        }
    }

    private static ApiException TransportException(Exception exception, CancellationToken callerToken)
    {
        if (callerToken.IsCancellationRequested)
        {
            return new ApiException(ApiErrorKind.Transport, "操作已取消。", innerException: exception);
        }

        var message = exception switch
        {
            TaskCanceledException => "连接或请求超时。",
            HttpRequestException { InnerException: SocketException } => "无法连接服务器，请检查地址、网络和系统代理。",
            HttpRequestException http when http.HttpRequestError == HttpRequestError.SecureConnectionError =>
                "TLS 连接失败，请确认服务器地址与证书域名一致。",
            _ => "网络请求失败，请检查服务器、网络和系统代理。"
        };
        return new ApiException(ApiErrorKind.Transport, message, innerException: exception);
    }

    private static async Task<byte[]> ReadResponseAsync(HttpResponseMessage response, bool unauthorizedIsSessionFailure, CancellationToken cancellationToken)
    {
        if (!response.IsSuccessStatusCode)
        {
            await EnsureSuccessAsync(response, unauthorizedIsSessionFailure, cancellationToken).ConfigureAwait(false);
        }

        return await ReadBoundedAsync(response.Content, MaxJsonResponseBytes, cancellationToken).ConfigureAwait(false);
    }

    private static async Task EnsureSuccessAsync(HttpResponseMessage response, bool unauthorizedIsSessionFailure, CancellationToken cancellationToken)
    {
        if (response.IsSuccessStatusCode)
        {
            return;
        }

        var data = await ReadBoundedAsync(response.Content, MaxErrorResponseBytes, cancellationToken).ConfigureAwait(false);
        string? publicMessage = null;
        try
        {
            publicMessage = JsonSerializer.Deserialize(data, AppJsonContext.Default.ErrorResponse)?.Message;
        }
        catch (JsonException)
        {
            // Non-JSON proxy errors are intentionally replaced by a generic status message.
        }

        var message = string.IsNullOrWhiteSpace(publicMessage)
            ? $"服务器返回 HTTP {(int)response.StatusCode}。"
            : publicMessage;
        if (response.StatusCode == HttpStatusCode.Unauthorized && unauthorizedIsSessionFailure)
        {
            throw new ApiException(ApiErrorKind.Unauthorized, "登录已过期，请重新登录。", (int)response.StatusCode);
        }

        throw new ApiException(ApiErrorKind.Server, message, (int)response.StatusCode);
    }

    private static async Task<byte[]> ReadBoundedAsync(HttpContent content, int limit, CancellationToken cancellationToken)
    {
        if (content.Headers.ContentLength is > 0 and var length && length > limit)
        {
            throw new ApiException(ApiErrorKind.InvalidResponse, "服务器响应超过客户端安全上限。");
        }

        await using var source = await content.ReadAsStreamAsync(cancellationToken).ConfigureAwait(false);
        using var destination = new MemoryStream(Math.Min((int)(content.Headers.ContentLength ?? 0), limit));
        var buffer = System.Buffers.ArrayPool<byte>.Shared.Rent(32 * 1024);
        try
        {
            int read;
            while ((read = await source.ReadAsync(buffer.AsMemory(0, buffer.Length), cancellationToken).ConfigureAwait(false)) != 0)
            {
                if (destination.Length + read > limit)
                {
                    throw new ApiException(ApiErrorKind.InvalidResponse, "服务器响应超过客户端安全上限。");
                }

                destination.Write(buffer, 0, read);
            }

            return destination.ToArray();
        }
        finally
        {
            System.Buffers.ArrayPool<byte>.Shared.Return(buffer);
        }
    }

    private static T Deserialize<T>(byte[] data, JsonTypeInfo<T> typeInfo)
    {
        try
        {
            return JsonSerializer.Deserialize(data, typeInfo)
                ?? throw new ApiException(ApiErrorKind.InvalidResponse, "服务器返回了无法识别的响应。");
        }
        catch (JsonException exception)
        {
            throw new ApiException(ApiErrorKind.InvalidResponse, "服务器返回了无法识别的响应。", innerException: exception);
        }
    }

    private async Task<ClientSnapshot> GetAuthenticatedSnapshotAsync(CancellationToken cancellationToken)
    {
        SessionCredential? credential;
        lock (_sync)
        {
            credential = _credential;
        }

        if (credential is null)
        {
            throw new ApiException(ApiErrorKind.NoSession, "登录已过期，请重新登录。");
        }

        if (credential.ExpiresAt <= DateTimeOffset.UtcNow.AddSeconds(30))
        {
            await RefreshCredentialAsync(null, cancellationToken).ConfigureAwait(false);
        }

        var snapshot = CaptureSnapshot();
        if (snapshot.Credential is null)
        {
            throw new ApiException(ApiErrorKind.NoSession, "登录已过期，请重新登录。");
        }

        return snapshot;
    }

    private async Task RefreshCredentialAsync(string? rejectedAccessToken, CancellationToken cancellationToken)
    {
        await _refreshGate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            ClientSnapshot snapshot;
            lock (_sync)
            {
                if (_credential is null)
                {
                    throw new ApiException(ApiErrorKind.NoSession, "登录已过期，请重新登录。");
                }

                if (rejectedAccessToken is not null && _credential.AccessToken != rejectedAccessToken)
                {
                    return;
                }

                if (rejectedAccessToken is null && _credential.ExpiresAt > DateTimeOffset.UtcNow.AddSeconds(30))
                {
                    return;
                }

                snapshot = new ClientSnapshot(_address, _credential, _generation);
            }

            try
            {
                var response = await SendPublicJsonAtAddressAsync(
                    snapshot.Address,
                    HttpMethod.Post,
                    "api/auth/refresh",
                    new RefreshRequest(snapshot.Credential!.RefreshToken),
                    AppJsonContext.Default.RefreshRequest,
                    AppJsonContext.Default.AuthResponse,
                    cancellationToken).ConfigureAwait(false);
                await PersistAsync(response, cancellationToken, snapshot.Generation).ConfigureAwait(false);
            }
            catch (ApiException exception) when (exception.StatusCode == (int)HttpStatusCode.Unauthorized)
            {
                await ClearCredentialAsync(cancellationToken).ConfigureAwait(false);
                throw new ApiException(ApiErrorKind.Unauthorized, "登录已过期，请重新登录。", exception.StatusCode, exception);
            }
        }
        finally
        {
            _refreshGate.Release();
        }
    }

    private async Task<SessionCredential> PersistAsync(AuthResponse response, CancellationToken cancellationToken, long? expectedGeneration = null)
    {
        var credential = SessionCredential.FromResponse(response);
        var snapshot = CaptureSnapshot();
        if (expectedGeneration is not null && snapshot.Generation != expectedGeneration)
        {
            throw new ApiException(ApiErrorKind.InvalidResponse, "服务器地址已更改，本次会话未保存。");
        }

        await _credentialStore.SaveAsync(snapshot.Address.DisplayValue, credential, cancellationToken).ConfigureAwait(false);
        lock (_sync)
        {
            if (_generation != snapshot.Generation)
            {
                throw new ApiException(ApiErrorKind.InvalidResponse, "服务器地址已更改，本次会话未启用。");
            }

            _credential = credential;
        }

        return credential;
    }

    private async Task ClearCredentialAsync(CancellationToken cancellationToken)
    {
        var snapshot = CaptureSnapshot();
        await _credentialStore.DeleteAsync(snapshot.Address.DisplayValue, cancellationToken).ConfigureAwait(false);
        lock (_sync)
        {
            if (_generation == snapshot.Generation)
            {
                _credential = null;
            }
        }
    }

    private ClientSnapshot CaptureSnapshot()
    {
        lock (_sync)
        {
            return new ClientSnapshot(_address, _credential, _generation);
        }
    }

    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }

        _disposed = true;
        _httpClient.Dispose();
        _refreshGate.Dispose();
    }

    private sealed record ClientSnapshot(ServerAddress Address, SessionCredential? Credential, long Generation);
}

public sealed record DownloadedFile(string Path, long ByteCount, string? MediaType);
