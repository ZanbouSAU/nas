namespace NasClientWindows.Services;

public enum ApiErrorKind
{
    InvalidResponse,
    Server,
    Unauthorized,
    NoSession,
    Transport,
    InvalidDownload
}

public sealed class ApiException : Exception
{
    public ApiException(ApiErrorKind kind, string message, int? statusCode = null, Exception? innerException = null)
        : base(message, innerException)
    {
        Kind = kind;
        StatusCode = statusCode;
    }

    public ApiErrorKind Kind { get; }
    public int? StatusCode { get; }

    public bool IsSessionFailure => Kind is ApiErrorKind.Unauthorized or ApiErrorKind.NoSession;
}
