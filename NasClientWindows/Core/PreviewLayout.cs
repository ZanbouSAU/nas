namespace NasClientWindows.Core;

public readonly record struct PreviewSize(double Width, double Height);
public readonly record struct PreviewOffsets(double Horizontal, double Vertical);

/// <summary>
/// Pure layout calculations for bounded media previews. Keeping these calculations outside XAML
/// makes zoom behavior deterministic and independently testable.
/// </summary>
public static class PreviewLayout
{
    public static PreviewSize Fit(double sourceWidth, double sourceHeight, double viewportWidth, double viewportHeight)
    {
        ValidatePositive(sourceWidth, nameof(sourceWidth));
        ValidatePositive(sourceHeight, nameof(sourceHeight));
        ValidatePositive(viewportWidth, nameof(viewportWidth));
        ValidatePositive(viewportHeight, nameof(viewportHeight));

        var scale = Math.Min(viewportWidth / sourceWidth, viewportHeight / sourceHeight);
        return new PreviewSize(sourceWidth * scale, sourceHeight * scale);
    }

    public static PreviewOffsets PreserveCenter(
        double contentWidth,
        double contentHeight,
        double viewportWidth,
        double viewportHeight,
        double horizontalOffset,
        double verticalOffset,
        float currentZoom,
        float targetZoom)
    {
        ValidatePositive(contentWidth, nameof(contentWidth));
        ValidatePositive(contentHeight, nameof(contentHeight));
        ValidatePositive(viewportWidth, nameof(viewportWidth));
        ValidatePositive(viewportHeight, nameof(viewportHeight));
        ValidatePositive(currentZoom, nameof(currentZoom));
        ValidatePositive(targetZoom, nameof(targetZoom));

        var centerX = contentWidth * currentZoom <= viewportWidth
            ? contentWidth / 2
            : (Math.Max(0, horizontalOffset) + viewportWidth / 2) / currentZoom;
        var centerY = contentHeight * currentZoom <= viewportHeight
            ? contentHeight / 2
            : (Math.Max(0, verticalOffset) + viewportHeight / 2) / currentZoom;

        return new PreviewOffsets(
            OffsetForCenter(contentWidth, viewportWidth, centerX, targetZoom),
            OffsetForCenter(contentHeight, viewportHeight, centerY, targetZoom));
    }

    private static double OffsetForCenter(double contentLength, double viewportLength, double center, float zoom)
    {
        var maximum = Math.Max(0, contentLength * zoom - viewportLength);
        return Math.Clamp(center * zoom - viewportLength / 2, 0, maximum);
    }

    private static void ValidatePositive(double value, string parameterName)
    {
        if (!double.IsFinite(value) || value <= 0)
        {
            throw new ArgumentOutOfRangeException(parameterName, "预览尺寸与缩放比例必须为有限正数。");
        }
    }
}
