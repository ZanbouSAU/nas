using Microsoft.UI.Xaml;

namespace NasClientWindows;

/// <summary>
/// Provides application-specific launch behavior.
/// </summary>
public partial class App : Application
{
    private Window? _window;

    public App()
    {
#if DEBUG
        UnhandledException += OnUnhandledException;
        AppDomain.CurrentDomain.UnhandledException += OnAppDomainUnhandledException;
#endif
        InitializeComponent();
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        _window = new MainWindow();
        _window.Activate();
    }

#if DEBUG
    private static void OnUnhandledException(object sender, Microsoft.UI.Xaml.UnhandledExceptionEventArgs args)
    {
        WriteDebugFailure(args.Exception);
    }

    private static void OnAppDomainUnhandledException(object sender, System.UnhandledExceptionEventArgs args)
    {
        if (args.ExceptionObject is Exception exception)
        {
            WriteDebugFailure(exception);
        }
    }

    internal static void WriteDebugFailure(Exception exception)
    {
        try
        {
            var message = $"{DateTimeOffset.Now:O}{Environment.NewLine}" +
                $"{exception.GetType().FullName}: {exception.Message}{Environment.NewLine}" +
                $"{exception.StackTrace}{Environment.NewLine}{Environment.NewLine}";
            File.AppendAllText(Path.Combine(Path.GetTempPath(), "NasClientWindows-debug.log"), message);
        }
        catch (IOException)
        {
            // Debug diagnostics must never replace the original failure.
        }
        catch (UnauthorizedAccessException)
        {
            // The application remains debuggable through the native debugger.
        }
    }
#endif
}
