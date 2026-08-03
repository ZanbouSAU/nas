using System.Security.Cryptography;
using System.Text.Json;
using NasClientWindows.Models;
using NasClientWindows.Serialization;
using Windows.Security.Cryptography;
using Windows.Security.Cryptography.DataProtection;

namespace NasClientWindows.Services;

public sealed partial class SecureCredentialStore : IDisposable
{
    private const int MaxCredentialBytes = 64 * 1024;
    private readonly string _directory;
    private readonly SemaphoreSlim _gate = new(1, 1);

    public SecureCredentialStore()
    {
        _directory = Path.Combine(
            AppDataPaths.LocalFolder,
            "ProtectedSessions");
    }

    public async Task SaveAsync(string account, SessionCredential credential, CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(account);
        ArgumentNullException.ThrowIfNull(credential);
        var plaintext = JsonSerializer.SerializeToUtf8Bytes(credential, AppJsonContext.Default.SessionCredential);
        if (plaintext.Length > MaxCredentialBytes)
        {
            throw new InvalidDataException("会话凭据超过本地安全存储限制。");
        }

        await _gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            var provider = new DataProtectionProvider("LOCAL=user");
            var input = CryptographicBuffer.CreateFromByteArray(plaintext);
            var protectedBuffer = await provider.ProtectAsync(input);
            CryptographicBuffer.CopyToByteArray(protectedBuffer, out var protectedBytes);
            await AtomicFile.WriteAsync(GetPath(account), protectedBytes, cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            CryptographicOperations.ZeroMemory(plaintext);
            _gate.Release();
        }
    }

    public async Task<SessionCredential?> LoadAsync(string account, CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(account);
        await _gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            var path = GetPath(account);
            if (!File.Exists(path))
            {
                return null;
            }

            var fileInfo = new FileInfo(path);
            if (fileInfo.Length is <= 0 or > MaxCredentialBytes * 4)
            {
                throw new InvalidDataException("本地会话数据已损坏。");
            }

            var protectedBytes = await File.ReadAllBytesAsync(path, cancellationToken).ConfigureAwait(false);
            var provider = new DataProtectionProvider();
            var input = CryptographicBuffer.CreateFromByteArray(protectedBytes);
            var plaintextBuffer = await provider.UnprotectAsync(input);
            CryptographicBuffer.CopyToByteArray(plaintextBuffer, out var plaintext);
            try
            {
                if (plaintext.Length > MaxCredentialBytes)
                {
                    throw new InvalidDataException("本地会话数据已损坏。");
                }

                return JsonSerializer.Deserialize(plaintext, AppJsonContext.Default.SessionCredential)
                    ?? throw new InvalidDataException("本地会话数据已损坏。");
            }
            finally
            {
                CryptographicOperations.ZeroMemory(plaintext);
            }
        }
        finally
        {
            _gate.Release();
        }
    }

    public async Task DeleteAsync(string account, CancellationToken cancellationToken = default)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(account);
        await _gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            File.Delete(GetPath(account));
        }
        finally
        {
            _gate.Release();
        }
    }

    private string GetPath(string account)
    {
        var digest = SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(account));
        return Path.Combine(_directory, $"{Convert.ToHexString(digest).ToLowerInvariant()}.session");
    }

    public void Dispose() => _gate.Dispose();
}
