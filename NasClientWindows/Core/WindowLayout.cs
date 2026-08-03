namespace NasClientWindows.Core;

public readonly record struct WindowBounds(int X, int Y, int Width, int Height);

/// <summary>
/// Calculates a centered initial window in physical screen pixels. AppWindow APIs use physical
/// coordinates, so deriving the size from the monitor work area keeps the visual result stable
/// across Windows display scale factors without guessing the current DPI.
/// </summary>
public static class WindowLayout
{
    private const double WorkAreaRatio = 0.86;
    private const int MaximumWidth = 2560;
    private const int MaximumHeight = 1600;

    public static WindowBounds CenteredInWorkArea(int x, int y, int width, int height)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(width);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(height);

        var targetWidth = Math.Min(width, Math.Min(MaximumWidth, (int)Math.Round(width * WorkAreaRatio)));
        var targetHeight = Math.Min(height, Math.Min(MaximumHeight, (int)Math.Round(height * WorkAreaRatio)));
        return new WindowBounds(
            checked(x + (width - targetWidth) / 2),
            checked(y + (height - targetHeight) / 2),
            targetWidth,
            targetHeight);
    }
}
