# CarlUI exe simgelerini üretir: assets\icons\<ad>.ico
# Hepsi aynı aileden: sakin, dikey degradeli yuvarlak kare ve ortada beyaz,
# sade bir işaret. Her .ico 16-256 px arası katmanlar içerir. Ayrıca tarayıcı
# eklentisinin simgelerini de aynı tarzda yeniler.
# Kullanım: powershell -ExecutionPolicy Bypass -File tools\make-icons.ps1 [-Palette azure|blue|graphite|slate] [-Preview yol.png] [-Only ad]
param([string]$Palette = 'azure', [string]$Preview = '', [string]$Only = '')

Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root 'assets\icons'
New-Item -ItemType Directory -Force $out | Out-Null

$sizes = 16, 20, 24, 32, 40, 48, 64, 256
function Hex([string]$h) { $v = [Convert]::ToInt32($h, 16); [System.Drawing.Color]::FromArgb(255, ($v -shr 16) -band 255, ($v -shr 8) -band 255, $v -band 255) }
# Zemin: üstte biraz açık, altta koyu, dikey ve sakin bir degrade.
$palettes = @{
    # Fluent Azure: açık mavi tepeden derin maviye üç duraklı degrade.
    'azure'    = @('70B7F7', '1769BC', '398FE0')
    'blue'     = @('2B88D8', '0F5FA8')
    'graphite' = @('4B515A', '2A2E34')
    'slate'    = @('4F6B85', '2F4459')
}
$c0 = Hex $palettes[$Palette][0]
$c1 = Hex $palettes[$Palette][1]
# İç ayrıntılar (dock yuvaları vb.) için zeminin bir ton koyusu.
$mid = [System.Drawing.Color]::FromArgb(255, [int](($c0.R + $c1.R) / 2), [int](($c0.G + $c1.G) / 2), [int](($c0.B + $c1.B) / 2))
# Üçüncü renk verildiyse degradenin orta durağı ve iç ayrıntı rengi odur.
$c2 = $null
if ($palettes[$Palette].Count -gt 2) { $c2 = Hex $palettes[$Palette][2]; $mid = $c2 }
$white = [System.Drawing.Color]::FromArgb(255, 255, 255, 255)
# Windows 11'de Segoe Fluent Icons, Windows 10'da aynı kod noktalarıyla Segoe MDL2 Assets.
$glyphFont = 'Segoe Fluent Icons'
if ((New-Object System.Drawing.FontFamily 'Segoe UI').Name -and -not ((New-Object System.Drawing.Text.InstalledFontCollection).Families.Name -contains $glyphFont)) { $glyphFont = 'Segoe MDL2 Assets' }

function RoundRect([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = [Math]::Min($r * 2, [Math]::Min($w, $h))
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $p
}

# Simge içeriği: 0..1 birim karede çizen betik blokları.
$marks = @{
    # Ana kabuk: üstte ada, altta dock.
    'carlui'   = { param($g, $s, $b) $g.FillPath($b, (RoundRect (0.32*$s) (0.22*$s) (0.36*$s) (0.12*$s) (0.06*$s))); $g.FillPath($b, (RoundRect (0.2*$s) (0.62*$s) (0.6*$s) (0.16*$s) (0.08*$s))) }
    # Dock: içinde üç simge yuvası olan çubuk.
    'dock'     = { param($g, $s, $b) $g.FillPath($b, (RoundRect (0.16*$s) (0.56*$s) (0.68*$s) (0.22*$s) (0.09*$s))); $h = New-Object System.Drawing.SolidBrush $mid; foreach ($i in 0..2) { $g.FillPath($h, (RoundRect ((0.24 + $i * 0.18)*$s) (0.61*$s) (0.14*$s) (0.12*$s) (0.04*$s))) } }
    # Ada: üstte yüzen hap.
    'island'   = { param($g, $s, $b) $g.FillPath($b, (RoundRect (0.2*$s) (0.36*$s) (0.6*$s) (0.24*$s) (0.12*$s))); $h = New-Object System.Drawing.SolidBrush $mid; $g.FillEllipse($h, (0.28*$s), (0.42*$s), (0.12*$s), (0.12*$s)) }
    'tray'     = 'E70E'
    'taskmgr'  = 'E9D9'
    'settings' = 'E713'
    'convert'  = 'E8AB'
    # Vault: kilit.
    'vault'    = 'E72E'
    'uninstall' = 'E74D'
    # Dosyalar: klasör.
    'files'    = {
        param($g, $s, $b)
        $pen = New-Object System.Drawing.Pen $white, ([float][Math]::Max(1.2, 0.05 * $s))
        $pen.LineJoin = 'Round'
        $pt = { param($x, $y) New-Object System.Drawing.PointF ($x * $s), ($y * $s) }
        $f = New-Object System.Drawing.Drawing2D.GraphicsPath
        $f.AddLines([System.Drawing.PointF[]]@((& $pt 0.24 0.29), (& $pt 0.42 0.29), (& $pt 0.48 0.36), (& $pt 0.76 0.36), (& $pt 0.76 0.72), (& $pt 0.24 0.72)))
        $f.CloseFigure()
        $g.DrawPath($pen, $f)
        $g.DrawLine($pen, (0.24 * $s), (0.45 * $s), (0.76 * $s), (0.45 * $s))
    }
    # Fotoğraflar: manzara resmi.
    'photos'   = {
        param($g, $s, $b)
        $pen = New-Object System.Drawing.Pen $white, ([float][Math]::Max(1.2, 0.05 * $s))
        $pen.LineJoin = 'Round'
        $g.DrawPath($pen, (RoundRect (0.24 * $s) (0.28 * $s) (0.52 * $s) (0.44 * $s) (0.05 * $s)))
        $pt = { param($x, $y) New-Object System.Drawing.PointF ($x * $s), ($y * $s) }
        $g.DrawLines($pen, [System.Drawing.PointF[]]@((& $pt 0.27 0.66), (& $pt 0.42 0.49), (& $pt 0.54 0.61), (& $pt 0.61 0.54), (& $pt 0.73 0.66)))
        $g.FillEllipse($b, (0.59 * $s), (0.35 * $s), (0.08 * $s), (0.08 * $s))
    }
    # Office: köşesi kıvrık belge, içinde satırlar.
    'office'   = { param($g, $s, $b) $g.FillPath($b, (RoundRect (0.27*$s) (0.17*$s) (0.46*$s) (0.66*$s) (0.06*$s))); $h = New-Object System.Drawing.SolidBrush $mid; foreach ($i in 0..3) { $w = if ($i -eq 3) { 0.18 } else { 0.30 }; $g.FillRectangle($h, (0.35*$s), ((0.33 + $i * 0.11)*$s), ($w*$s), [Math]::Max(1, 0.05*$s)) } }
    # Takvim ve saat: Windows simge yazı tipinden.
    'calendar' = 'E787'
    'clock'    = 'E917'
    # Playlist Aktarıcı: şarkı satırları ve sağa giden ok.
    'playlist' = {
        param($g, $s, $b)
        $pen = New-Object System.Drawing.Pen $white, ([float][Math]::Max(1.2, 0.065 * $s))
        $pen.StartCap = 'Round'; $pen.EndCap = 'Round'; $pen.LineJoin = 'Round'
        $pt = { param($x, $y) New-Object System.Drawing.PointF ($x * $s), ($y * $s) }
        $g.DrawLine($pen, (& $pt 0.26 0.31), (& $pt 0.74 0.31))
        $g.DrawLine($pen, (& $pt 0.26 0.47), (& $pt 0.56 0.47))
        $g.DrawLine($pen, (& $pt 0.26 0.68), (& $pt 0.74 0.68))
        $g.DrawLines($pen, [System.Drawing.PointF[]]@((& $pt 0.62 0.56), (& $pt 0.74 0.68), (& $pt 0.62 0.80)))
    }
    # Sensörler: termometre.
    'sensors'  = { param($g, $s, $b) $g.FillPath($b, (RoundRect (0.43*$s) (0.18*$s) (0.14*$s) (0.46*$s) (0.07*$s))); $g.FillEllipse($b, (0.36*$s), (0.56*$s), (0.28*$s), (0.28*$s)) }
}

function Render([string]$name, [int]$s) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.TextRenderingHint = 'AntiAliasGridFit'
    $g.PixelOffsetMode = 'HighQuality'
    $g.Clear([System.Drawing.Color]::Transparent)
    $pad = if ($s -le 20) { 0 } else { [Math]::Round($s * 0.04) }
    $rect = New-Object System.Drawing.RectangleF $pad, $pad, ($s - 2 * $pad), ($s - 2 * $pad)
    $grad = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rect, $c0, $c1, 90.0
    if ($c2) {
        $blend = New-Object System.Drawing.Drawing2D.ColorBlend 3
        $blend.Colors = [System.Drawing.Color[]]@($c0, $c2, $c1)
        $blend.Positions = [float[]]@(0, 0.4, 1)
        $grad.InterpolationColors = $blend
    }
    $g.FillPath($grad, (RoundRect $pad $pad ($s - 2 * $pad) ($s - 2 * $pad) (($s - 2 * $pad) * 0.24)))
    $wb = New-Object System.Drawing.SolidBrush $white
    $m = $marks[$name]
    if ($m -is [string]) {
        $font = New-Object System.Drawing.Font $glyphFont,([float]($s * 0.5)), ([System.Drawing.FontStyle]::Regular), ([System.Drawing.GraphicsUnit]::Pixel)
        $sf = New-Object System.Drawing.StringFormat
        $sf.Alignment = 'Center'; $sf.LineAlignment = 'Center'
        $glyph = [string][char][Convert]::ToInt32($m, 16)
        $g.DrawString($glyph, $font, $wb, (New-Object System.Drawing.RectangleF 0, ($s * 0.02), $s, $s), $sf)
        # MDL2'deki kilit glifinde anahtar deliği yok; kasa simgesine ekle.
        if ($name -eq 'vault' -and $glyphFont -ne 'Segoe Fluent Icons') { $g.FillEllipse($wb, (0.47 * $s), (0.56 * $s), (0.06 * $s), (0.06 * $s)) }
    } else {
        & $m $g $s $wb
    }
    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    if ($s -ge 256 -or $forcePng) {
        $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    } else {
        # Küçük boyutlar klasik 32 bit DIB: her Windows API'si okuyabilsin.
        $w = New-Object System.IO.BinaryWriter $ms
        $w.Write([UInt32]40); $w.Write([Int32]$s); $w.Write([Int32]($s * 2)); $w.Write([UInt16]1); $w.Write([UInt16]32)
        $w.Write([UInt32]0); $w.Write([UInt32]0); $w.Write([Int32]0); $w.Write([Int32]0); $w.Write([UInt32]0); $w.Write([UInt32]0)
        for ($y = $s - 1; $y -ge 0; $y--) {
            for ($x = 0; $x -lt $s; $x++) {
                $c = $bmp.GetPixel($x, $y)
                $w.Write([byte]$c.B); $w.Write([byte]$c.G); $w.Write([byte]$c.R); $w.Write([byte]$c.A)
            }
        }
        $maskRow = [Math]::Ceiling($s / 32) * 4
        $w.Write((New-Object byte[] ($maskRow * $s)))
        $w.Flush()
    }
    $bmp.Dispose()
    , $ms.ToArray()
}

if ($Preview) {
    # Önizleme: her simgenin 256 ve 32 px hali yan yana, tek PNG.
    $names = @($marks.Keys | Sort-Object)
    $sheet = New-Object System.Drawing.Bitmap (140 * $names.Count), 190
    $sg = [System.Drawing.Graphics]::FromImage($sheet); $sg.Clear([System.Drawing.Color]::FromArgb(255, 243, 243, 243))
    for ($i = 0; $i -lt $names.Count; $i++) {
        foreach ($pair in @(@(256, 128, 6), @(32, 32, 146))) {
            $ms = New-Object System.IO.MemoryStream (, (Render $names[$i] 256))
            $img = [System.Drawing.Image]::FromStream($ms)
            if ($pair[0] -eq 32) { $small = New-Object System.Drawing.Bitmap $img, 32, 32; $sg.DrawImage($small, $i * 140 + 54, $pair[2]) } else { $sg.DrawImage($img, $i * 140 + 6, $pair[2], 128, 128) }
        }
    }
    $sheet.Save($Preview)
    return
}

# İndirmeler (uygulama ve tarayıcı eklentisi): aynı zemin üstünde indirme oku.
$marks['downloads'] = {
    param($g, $s, $b)
    $pen = New-Object System.Drawing.Pen $white, ([float](0.078 * $s))
    $pen.StartCap = 'Round'; $pen.EndCap = 'Round'; $pen.LineJoin = 'Round'
    $g.DrawLine($pen, (0.38 * $s), (0.26 * $s), (0.62 * $s), (0.26 * $s))
    $g.DrawLine($pen, (0.5 * $s), (0.41 * $s), (0.5 * $s), (0.68 * $s))
    $g.DrawLines($pen, [System.Drawing.PointF[]]@((New-Object System.Drawing.PointF (0.37 * $s), (0.56 * $s)), (New-Object System.Drawing.PointF (0.5 * $s), (0.69 * $s)), (New-Object System.Drawing.PointF (0.63 * $s), (0.56 * $s))))
    $g.DrawLine($pen, (0.33 * $s), (0.79 * $s), (0.67 * $s), (0.79 * $s))
}

foreach ($name in $marks.Keys) {
    if ($Only -and $name -ne $Only) { continue }
    $pngs = @($sizes | ForEach-Object { , (Render $name $_) })
    $fs = New-Object System.IO.MemoryStream
    $w = New-Object System.IO.BinaryWriter $fs
    $w.Write([UInt16]0); $w.Write([UInt16]1); $w.Write([UInt16]$sizes.Count)
    $offset = 6 + 16 * $sizes.Count
    for ($i = 0; $i -lt $sizes.Count; $i++) {
        $s = $sizes[$i]; $len = $pngs[$i].Length
        $w.Write([byte]($s % 256)); $w.Write([byte]($s % 256)); $w.Write([byte]0); $w.Write([byte]0)
        $w.Write([UInt16]1); $w.Write([UInt16]32); $w.Write([UInt32]$len); $w.Write([UInt32]$offset)
        $offset += $len
    }
    foreach ($p in $pngs) { $w.Write($p) }
    [IO.File]::WriteAllBytes((Join-Path $out "$name.ico"), $fs.ToArray())
    # Önizleme için 256 px PNG.
    [IO.File]::WriteAllBytes((Join-Path $out "$name.png"), $pngs[-1])
    Write-Output "$name.ico"
}
if ($Only) { return }
$forcePng = $true
$ext = Join-Path $root 'extension'
foreach ($s in 16, 32, 48, 96, 128) {
    [IO.File]::WriteAllBytes((Join-Path $ext "carlui-downloads\icons\icon-$s.png"), (Render 'downloads' $s))
}
[IO.File]::WriteAllBytes((Join-Path $ext 'carlui-extension-logo.png'), (Render 'downloads' 1024))
Write-Output 'extension icons'
