# Geliştirme: ayarlar ya da görev yöneticisi ekranlarını pencere açmadan
# PNG olarak çizer (akrilik pencerenin ekran görüntüsü uzaktan/kilitliyken boş
# geliyor). Çıktı: target\snap\*.png
#
#   .\tools\snap.ps1 settings                        # bütün ayar sayfaları
#   .\tools\snap.ps1 settings -Pages dock,look       # yalnızca bunlar
#   .\tools\snap.ps1 settings -Jump dock "Canlı hava"
#   .\tools\snap.ps1 taskmgr                         # görev yöneticisi sekmeleri
#   .\tools\snap.ps1 taskmgr -Compact                # düşük çözünürlük düzeni
#   .\tools\snap.ps1 taskmgr -Build                  # önce o paketi derle
param(
    [Parameter(Mandatory)][ValidateSet('settings', 'taskmgr')][string]$App,
    [string]$Pages,
    [string[]]$Jump,
    [switch]$Compact,
    [switch]$Build,
    [string]$Out
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
if (-not $Out) { $Out = Join-Path $root 'target\snap' }
New-Item -ItemType Directory -Force $Out | Out-Null

if ($Build) {
    Push-Location $root
    # PowerShell 5.1: 'Stop' altında cargo'nun stderr ilerleme satırları hata sayılır.
    $ErrorActionPreference = 'Continue'
    try { cargo build --release -p "carlui-$App"; if ($LASTEXITCODE) { throw "derleme başarısız" } } finally { Pop-Location; $ErrorActionPreference = 'Stop' }
}
$exe = Join-Path $root "target\release\carlui-$App.exe"
if (-not (Test-Path $exe)) { throw "derlenmemiş: $exe (-Build ekle)" }

$env:CARLUI_SNAPSHOT = $Out
$env:CARLUI_SNAPSHOT_PAGES = $Pages
$env:CARLUI_COMPACT = if ($Compact) { '1' } else { '' }
$args2 = @()
if ($Jump) { $args2 = @('--jump') + $Jump }
try {
    $p = Start-Process $exe -ArgumentList ($args2 | ForEach-Object { if ($_ -match ' ') { "`"$_`"" } else { $_ } }) -PassThru -Wait -NoNewWindow
} finally {
    Remove-Item Env:CARLUI_SNAPSHOT, Env:CARLUI_SNAPSHOT_PAGES, Env:CARLUI_COMPACT -ErrorAction SilentlyContinue
}

Add-Type -AssemblyName System.Drawing
$made = @()
foreach ($b in Get-ChildItem $Out -Filter *.bmp) {
    $png = [IO.Path]::ChangeExtension($b.FullName, '.png')
    $img = [System.Drawing.Bitmap]::new($b.FullName)
    try { $img.Save($png, [System.Drawing.Imaging.ImageFormat]::Png) } finally { $img.Dispose() }
    Remove-Item $b.FullName
    $made += $png
}
if (-not $made) { throw "görüntü çıkmadı (çıkış kodu $($p.ExitCode))" }
$made
