using System.Net;
using System.Net.Sockets;

namespace NasClientWindows.Core;

public sealed class ServerAddressException(string message) : ArgumentException(message);

/// <summary>
/// Validated and normalized NAS API base address. Public hosts must use HTTPS so credentials and
/// bearer tokens can never be sent over cleartext by configuration mistake.
/// </summary>
public sealed record ServerAddress
{
    private ServerAddress(Uri uri)
    {
        Uri = uri;
        UsesUnencryptedHttp = uri.Scheme == Uri.UriSchemeHttp;
    }

    public Uri Uri { get; }
    public bool UsesUnencryptedHttp { get; }
    public string DisplayValue => Uri.AbsoluteUri.TrimEnd('/');

    public static ServerAddress Parse(string rawValue)
    {
        var value = rawValue.Trim();
        if (!System.Uri.TryCreate(value, UriKind.Absolute, out var uri) || string.IsNullOrWhiteSpace(uri.Host))
        {
            throw new ServerAddressException("服务器地址无效。请输入包含 HTTP/HTTPS 协议和端口的地址。");
        }

        if (!string.IsNullOrEmpty(uri.UserInfo))
        {
            throw new ServerAddressException("服务器地址不能包含用户名或密码。");
        }

        if (!string.IsNullOrEmpty(uri.Query) || !string.IsNullOrEmpty(uri.Fragment))
        {
            throw new ServerAddressException("服务器地址不能包含查询参数或片段。");
        }

        if (uri.Scheme != System.Uri.UriSchemeHttp && uri.Scheme != System.Uri.UriSchemeHttps)
        {
            throw new ServerAddressException("仅支持 HTTP 或 HTTPS。");
        }

        if (uri.AbsolutePath.Split('/', StringSplitOptions.RemoveEmptyEntries).Any(part => part is "." or ".."))
        {
            throw new ServerAddressException("服务器地址包含无效路径。");
        }

        if (uri.Scheme == System.Uri.UriSchemeHttp && !IsLocalHost(uri.Host))
        {
            throw new ServerAddressException("远程服务器必须使用 HTTPS；HTTP 仅限本机或局域网。");
        }

        var builder = new UriBuilder(uri)
        {
            Scheme = uri.Scheme.ToLowerInvariant(),
            Host = uri.Host.ToLowerInvariant(),
            Path = uri.AbsolutePath.TrimEnd('/'),
            Query = string.Empty,
            Fragment = string.Empty
        };
        return new ServerAddress(builder.Uri);
    }

    public Uri Endpoint(string relativePath, IReadOnlyDictionary<string, string?>? query = null)
    {
        var baseValue = DisplayValue + "/";
        var endpoint = new Uri(new Uri(baseValue, UriKind.Absolute), relativePath.TrimStart('/'));
        if (query is null || query.Count == 0)
        {
            return endpoint;
        }

        var builder = new UriBuilder(endpoint)
        {
            Query = string.Join("&", query.Select(pair =>
                $"{Uri.EscapeDataString(pair.Key)}={Uri.EscapeDataString(pair.Value ?? string.Empty)}"))
        };
        return builder.Uri;
    }

    public static bool IsLocalHost(string host)
    {
        var normalized = host.Trim('[', ']').ToLowerInvariant();
        if (normalized is "localhost" or "::1" || normalized.EndsWith(".local", StringComparison.Ordinal))
        {
            return true;
        }

        if (!normalized.Contains('.') && !normalized.Contains(':'))
        {
            return true;
        }

        if (!IPAddress.TryParse(normalized, out var address))
        {
            return false;
        }

        if (IPAddress.IsLoopback(address))
        {
            return true;
        }

        if (address.AddressFamily == AddressFamily.InterNetworkV6)
        {
            var bytes = address.GetAddressBytes();
            return address.IsIPv6LinkLocal || (bytes[0] & 0xFE) == 0xFC;
        }

        var octets = address.GetAddressBytes();
        return octets[0] == 10
            || (octets[0] == 127)
            || (octets[0] == 169 && octets[1] == 254)
            || (octets[0] == 172 && octets[1] is >= 16 and <= 31)
            || (octets[0] == 192 && octets[1] == 168);
    }
}
