using System.Text.Json.Serialization;
using NasClientWindows.Models;

namespace NasClientWindows.Serialization;

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.CamelCase,
    PropertyNameCaseInsensitive = true,
    GenerationMode = JsonSourceGenerationMode.Metadata)]
[JsonSerializable(typeof(AuthResponse))]
[JsonSerializable(typeof(ChallengeResponse))]
[JsonSerializable(typeof(MessageResponse))]
[JsonSerializable(typeof(EmptyRequest))]
[JsonSerializable(typeof(ErrorResponse))]
[JsonSerializable(typeof(PathRequest))]
[JsonSerializable(typeof(EmailCodeRequest))]
[JsonSerializable(typeof(LoginRequest))]
[JsonSerializable(typeof(VerificationRequest))]
[JsonSerializable(typeof(RefreshRequest))]
[JsonSerializable(typeof(DeleteAccountRequest))]
[JsonSerializable(typeof(SaveTextRequest))]
[JsonSerializable(typeof(TransferRequest))]
[JsonSerializable(typeof(RequestEmailChangeCode))]
[JsonSerializable(typeof(RegisterRequest))]
[JsonSerializable(typeof(ResetPasswordRequest))]
[JsonSerializable(typeof(FileListResponse))]
[JsonSerializable(typeof(UploadResponse))]
[JsonSerializable(typeof(UploadZipResponse))]
[JsonSerializable(typeof(TextContentResponse))]
[JsonSerializable(typeof(DownloadTicketResponse))]
[JsonSerializable(typeof(BinaryChunkResponse))]
[JsonSerializable(typeof(SaveBinaryChunkRequest))]
[JsonSerializable(typeof(SessionCredential))]
[JsonSerializable(typeof(PersistentState))]
internal sealed partial class AppJsonContext : JsonSerializerContext;
