param(
    [string]$Source = (Join-Path $PSScriptRoot '..\Assets\head.jpg'),
    [string]$Destination = (Join-Path $PSScriptRoot '..\Assets')
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$sourcePath = [System.IO.Path]::GetFullPath($Source)
$destinationPath = [System.IO.Path]::GetFullPath($Destination)
if (-not [System.IO.File]::Exists($sourcePath)) {
    throw "App icon source not found: $sourcePath"
}

[System.IO.Directory]::CreateDirectory($destinationPath) | Out-Null
$sourceImage = [System.Drawing.Image]::FromFile($sourcePath)

function New-IconBitmap([int]$width, [int]$height, [bool]$fillCanvas) {
    $bitmap = [System.Drawing.Bitmap]::new(
        $width,
        $height,
        [System.Drawing.Imaging.PixelFormat]::Format32bppPArgb)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.Clear([System.Drawing.Color]::White)
        $graphics.CompositingMode = [System.Drawing.Drawing2D.CompositingMode]::SourceOver
        $graphics.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
        $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality

        if ($fillCanvas) {
            $size = [Math]::Max($width, $height)
            $destinationRectangle = [System.Drawing.Rectangle]::new(
                [int](($width - $size) / 2),
                [int](($height - $size) / 2),
                $size,
                $size)
        } else {
            # Wide tile and splash assets keep the square artwork centered with breathing room.
            $size = [int][Math]::Round([Math]::Min($width * 0.62, $height * 0.84))
            $destinationRectangle = [System.Drawing.Rectangle]::new(
                [int](($width - $size) / 2),
                [int](($height - $size) / 2),
                $size,
                $size)
        }

        $attributes = [System.Drawing.Imaging.ImageAttributes]::new()
        try {
            $attributes.SetWrapMode([System.Drawing.Drawing2D.WrapMode]::TileFlipXY)
            $graphics.DrawImage(
                $sourceImage,
                $destinationRectangle,
                0,
                0,
                $sourceImage.Width,
                $sourceImage.Height,
                [System.Drawing.GraphicsUnit]::Pixel,
                $attributes)
        } finally {
            $attributes.Dispose()
        }
    } finally {
        $graphics.Dispose()
    }

    return $bitmap
}

function Save-Asset([string]$name, [int]$width, [int]$height, [bool]$fillCanvas = $true) {
    $bitmap = New-IconBitmap $width $height $fillCanvas
    try {
        $path = Join-Path $destinationPath $name
        $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        Write-Host ("Generated {0} ({1}x{2})" -f $name, $width, $height)
    } finally {
        $bitmap.Dispose()
    }
}

try {
    $scales = @(
        @{ Name = 100; Factor = 1.00 },
        @{ Name = 125; Factor = 1.25 },
        @{ Name = 150; Factor = 1.50 },
        @{ Name = 200; Factor = 2.00 },
        @{ Name = 400; Factor = 4.00 }
    )
    foreach ($scale in $scales) {
        $factor = [double]$scale.Factor
        Save-Asset "Square44x44Logo.scale-$($scale.Name).png" ([int][Math]::Round(44 * $factor)) ([int][Math]::Round(44 * $factor))
        Save-Asset "Square150x150Logo.scale-$($scale.Name).png" ([int][Math]::Round(150 * $factor)) ([int][Math]::Round(150 * $factor))
        Save-Asset "LockScreenLogo.scale-$($scale.Name).png" ([int][Math]::Round(24 * $factor)) ([int][Math]::Round(24 * $factor))
        Save-Asset "Wide310x150Logo.scale-$($scale.Name).png" ([int][Math]::Round(310 * $factor)) ([int][Math]::Round(150 * $factor)) $false
        Save-Asset "SplashScreen.scale-$($scale.Name).png" ([int][Math]::Round(620 * $factor)) ([int][Math]::Round(300 * $factor)) $false
    }

    foreach ($targetSize in 16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256) {
        Save-Asset "Square44x44Logo.targetsize-$targetSize.png" $targetSize $targetSize
        Save-Asset "Square44x44Logo.targetsize-$($targetSize)_altform-unplated.png" $targetSize $targetSize
        Save-Asset "Square44x44Logo.targetsize-$($targetSize)_altform-lightunplated.png" $targetSize $targetSize
        Save-Asset "Square44x44Logo.targetsize-$($targetSize)_altform-darkunplated.png" $targetSize $targetSize
    }

    Save-Asset 'StoreLogo.png' 50 50
} finally {
    $sourceImage.Dispose()
}
