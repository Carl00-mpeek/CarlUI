# Geliştirme: target\release'deki değişen exe'leri kurulu CarlUI'nin üstüne
# kopyalar ve yalnızca değişen modülleri yeniden başlatır.
#
#   .\tools\hot-install.ps1           # yalnızca kopyala
#   .\tools\hot-install.ps1 -Build    # önce cargo build --release --workspace
#
# Kilitli exe (çalışan program) silinemez ama yeniden adlandırılabilir: eskisi
# `<ad>.exe.tN` olur, yenisi yerine konur. carlui.exe (gözetmen) ASLA
# kapatılmaz; onu yeniden başlatan bir şey yok, kabuk ölü kalır. Yeni
# carlui.exe (ve içindeki başlatıcı/arama) bir sonraki açılışta devreye girer.
param(
    [switch]$Build,
    [string]$Dest = "$env:LOCALAPPDATA\Programs\CarlUI"
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$src = Join-Path $root 'target\release'

if ($Build) {
    Push-Location $root
    try { cargo build --release --workspace; if ($LASTEXITCODE) { throw "derleme başarısız" } } finally { Pop-Location }
}
if (-not (Test-Path $Dest)) { throw "kurulum yok: $Dest" }

$changed = @()
foreach ($f in Get-ChildItem $Dest -Filter *.exe) {
    $s = Join-Path $src $f.Name
    if (-not (Test-Path $s)) { continue }
    if ((Get-FileHash $s).Hash -eq (Get-FileHash $f.FullName).Hash) { continue }
    try {
        Copy-Item $s $f.FullName -Force
    } catch {
        $n = 1
        while (Test-Path "$($f.FullName).t$n") { $n++ }
        Rename-Item $f.FullName "$($f.Name).t$n"
        Copy-Item $s $f.FullName
    }
    $changed += $f.BaseName
}
# Gelişmiş köşe kipinin DWM DLL'i (kuruluma girmez; geliştirmede exe'lerin
# yanına konur ki gelişmiş kip indirmeden çalışsın). cargo `carlui_dwm.dll`
# üretir; kodun beklediği ad `carlui-dwm.dll`.
$dwmSrc = Join-Path $src 'carlui_dwm.dll'
if (Test-Path $dwmSrc) {
    $dwmDst = Join-Path $Dest 'carlui-dwm.dll'
    if (-not (Test-Path $dwmDst) -or (Get-FileHash $dwmSrc).Hash -ne (Get-FileHash $dwmDst).Hash) {
        try { Copy-Item $dwmSrc $dwmDst -Force; $changed += 'carlui-dwm.dll' } catch {}
    }
}

if (-not $changed) { 'Değişen exe yok.'; return }
"Kopyalandı: $($changed -join ', ')"

# Gözetmenin başlattığı modüller kapatılınca yenisiyle geri gelir. Ayarlar ve
# kurulum kullanıcı açar; onlara dokunulmaz.
$skip = 'carlui', 'carlui-settings', 'carlui-setup'
foreach ($m in $changed | Where-Object { $skip -notcontains $_ }) {
    Get-Process $m -ErrorAction SilentlyContinue | Stop-Process -Force
}
if ($changed -contains 'carlui') { 'Not: carlui.exe değişti; yeni sürüm bir sonraki açılışta çalışır.' }

# Eski kopyalar artık kilitli değilse temizlenir.
Get-ChildItem $Dest -Filter *.exe.t* | ForEach-Object { try { Remove-Item $_.FullName -Force } catch {} }
