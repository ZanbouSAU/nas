using System.Runtime.InteropServices;
using Windows.Storage;

namespace NasClientWindows.Services;

/// <summary>
/// Resolves per-user application storage for both packaged MSIX builds and
/// self-contained unpackaged diagnostic builds.
/// </summary>
internal static class AppDataPaths
{
    private static readonly Lazy<string> LocalFolderValue = new(CreateLocalFolder);
    private static readonly Lazy<string> TemporaryFolderValue = new(CreateTemporaryFolder);

    public static string LocalFolder => LocalFolderValue.Value;

    public static string TemporaryFolder => TemporaryFolderValue.Value;

    private static string CreateLocalFolder()
    {
        try
        {
            return ApplicationData.Current.LocalFolder.Path;
        }
        catch (COMException)
        {
            return CreateUnpackagedLocalFolder();
        }
        catch (InvalidOperationException)
        {
            return CreateUnpackagedLocalFolder();
        }
    }

    private static string CreateTemporaryFolder()
    {
        try
        {
            return ApplicationData.Current.TemporaryFolder.Path;
        }
        catch (COMException)
        {
            return CreateUnpackagedTemporaryFolder();
        }
        catch (InvalidOperationException)
        {
            return CreateUnpackagedTemporaryFolder();
        }
    }

    private static string CreateUnpackagedLocalFolder()
    {
        var path = Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "NasClientWindows");
        Directory.CreateDirectory(path);
        return path;
    }

    private static string CreateUnpackagedTemporaryFolder()
    {
        var path = Path.Combine(Path.GetTempPath(), "NasClientWindows");
        Directory.CreateDirectory(path);
        return path;
    }
}
