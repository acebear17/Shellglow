# SPDX-License-Identifier: GPL-3.0-only
# Makes what the installer's pages show (ADR 0034) into <Out>: side.bmp (first and last page), banner.bmp (the pages
# between) and licence.rtf (LICENSE, as Windows Installer wants it). Made at build time from the app's own logo and
# licence, so there is no second copy of either to keep in step.
param([Parameter(Mandatory)] [string] $Out)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path

# From the dark and light looks in crates/shellglow-ui/ui/theme.slint. The text goes on the light part: Windows
# Installer draws it black.
$dark = [System.Drawing.ColorTranslator]::FromHtml('#14161a')
$glow = [System.Drawing.ColorTranslator]::FromHtml('#f0a94b')
$name = [System.Drawing.ColorTranslator]::FromHtml('#ece7da')
$light = [System.Drawing.ColorTranslator]::FromHtml('#faf7f0')

# The largest picture in the icon, a 256-pixel PNG. (System.Drawing's own Icon class doesn't find that size.)
$ico = [System.IO.File]::ReadAllBytes("$root\crates\shellglow-ui\ui\icons\logo.ico")
$logo = $null
for ($i = 0; $i -lt [BitConverter]::ToUInt16($ico, 4); $i++) {
    $at = 6 + 16 * $i
    if ($ico[$at] -ne 0) { continue }
    $stream = [System.IO.MemoryStream]::new($ico, [BitConverter]::ToInt32($ico, $at + 12), [BitConverter]::ToInt32($ico, $at + 8))
    $logo = [System.Drawing.Image]::FromStream($stream)
}
if (-not $logo) { throw 'logo.ico has no 256-pixel picture' }

# Twice the size Windows Installer asks for, so the pictures stay sharp on a screen with larger text.
function New-Picture([int] $Width, [int] $Height, [string] $File, [scriptblock] $Draw) {
    $picture = New-Object System.Drawing.Bitmap $Width, $Height, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($picture)
    $g.SmoothingMode = 'AntiAlias'
    $g.InterpolationMode = 'HighQualityBicubic'
    $g.PixelOffsetMode = 'HighQuality'
    $g.TextRenderingHint = 'AntiAlias'
    $g.Clear($light)
    & $Draw $g
    $g.Dispose()
    $picture.Save((Join-Path $Out $File), [System.Drawing.Imaging.ImageFormat]::Bmp)
    $picture.Dispose()
}

New-Picture 986 624 'side.bmp' {
    param($g)
    $g.FillRectangle((New-Object System.Drawing.SolidBrush $dark), 0, 0, 328, 624)
    # A soft light behind the logo.
    $round = New-Object System.Drawing.Drawing2D.GraphicsPath
    $round.AddEllipse(-76, -10, 480, 480)
    $soft = New-Object System.Drawing.Drawing2D.PathGradientBrush $round
    $soft.CenterColor = [System.Drawing.Color]::FromArgb(70, $glow)
    $soft.SurroundColors = @([System.Drawing.Color]::FromArgb(0, $glow))
    $g.SetClip((New-Object System.Drawing.Rectangle 0, 0, 328, 624))
    $g.FillPath($soft, $round)
    $g.ResetClip()
    $g.DrawImage($logo, 84, 150, 160, 160)
    $middle = New-Object System.Drawing.StringFormat
    $middle.Alignment = 'Center'
    $font = New-Object System.Drawing.Font 'Segoe UI Semibold', 40, ([System.Drawing.FontStyle]::Regular), ([System.Drawing.GraphicsUnit]::Pixel)
    $g.DrawString('Shellglow', $font, (New-Object System.Drawing.SolidBrush $name), (New-Object System.Drawing.RectangleF 0, 336, 328, 60), $middle)
    $g.FillRectangle((New-Object System.Drawing.SolidBrush $glow), 328, 0, 4, 624)
}
New-Picture 986 116 'banner.bmp' {
    param($g)
    $g.DrawImage($logo, 890, 22, 72, 72)
}
$logo.Dispose()

# One paragraph of RTF for each of the licence's; lines set in from the margin keep their breaks (headings, the notice
# to copy). Only white space changes.
$text = [System.IO.File]::ReadAllText("$root\LICENSE")
$paragraphs = foreach ($p in ($text -replace "`r", '').Trim("`n") -split "\n\s*\n") {
    $said = ''
    foreach ($line in $p -split "\n") {
        $plain = ($line.Trim() -replace '([\\{}])', '\$1')
        $plain = [regex]::Replace($plain, '[^\x00-\x7f]', { param($m) '\u{0}?' -f [int][char]$m.Value })
        if ($said -eq '') { $said = $plain } elseif ($line -match '^\s{4}') { $said += "\line $plain" } else { $said += " $plain" }
    }
    "$said\par\par"
}
$rtf = "{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\fs17`r`n$($paragraphs -join "`r`n")`r`n}"
[System.IO.File]::WriteAllText((Join-Path $Out 'licence.rtf'), $rtf, [System.Text.Encoding]::ASCII)
