# Geliştirme: target\fast'taki değişen exe'leri kurulu CarlUI'nin üstüne
# kopyalar ve yalnızca değişen modülleri yeniden başlatır.
#
#   .\tools\hot-install.ps1           # yalnızca kopyala
#   .\tools\hot-install.ps1 -Build    # önce hızlı derleme (`fast` profili, kurucu hariç)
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
$src = Join-Path $root 'target\fast'

if ($Build) {
    Push-Location $root
    # cargo ilerlemeyi stderr'e yazar; 'Stop' altında yönlendirilince PS 5.1
    # bunu ölümcül hata sayar. Derleme süresince gevşetilir, sonuç çıkış kodundan.
    $ErrorActionPreference = 'Continue'
    try { cargo build --profile fast --workspace --exclude carlui-setup; if ($LASTEXITCODE) { throw "derleme başarısız" } } finally { Pop-Location; $ErrorActionPreference = 'Stop' }
}
if (-not (Test-Path $Dest)) { throw "kurulum yok: $Dest" }

# Kurulumdan sonra eklenen program: kurucu listesinde var, kurulu klasörde yok.
$new = Join-Path $src 'carlui-corners.exe'
if ((Test-Path $new) -and -not (Test-Path (Join-Path $Dest 'carlui-corners.exe'))) { Copy-Item $new $Dest; 'Eklendi: carlui-corners' }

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

if (-not $changed) { 'Değişen exe yok.'; return }
"Kopyalandı: $($changed -join ', ')"

# Gözetmenin başlattığı modüller kapatılınca yenisiyle geri gelir. Ayarlar ve
# kurulum kullanıcı açar; onlara dokunulmaz.
# carlui-corners Program Files'taki kendi kopyasından çalışır.
$skip = 'carlui', 'carlui-settings', 'carlui-setup', 'carlui-corners'
foreach ($m in $changed | Where-Object { $skip -notcontains $_ }) {
    # Yükseltilmiş çalışan modül (ör. sensors) erişim engeli verir; uyarıp geçilir.
    foreach ($p in Get-Process $m -ErrorAction SilentlyContinue) {
        # taskkill /F çıkış kodunu 1 yapar (Görev Yöneticisi gibi): gözetmen bunu
        # bilerek kapatma sayar. Stop-Process -1 bırakır, o da "çöktü" bildirimi çıkarır.
        # stderr 'Stop' altında PS 5.1'de betiği durdurur; cmd içinde yutulur.
        cmd.exe /c "taskkill /F /PID $($p.Id) >nul 2>&1"
        if ($LASTEXITCODE) { "Uyarı: $m kapatılamadı (yönetici?); yeni sürüm bir sonraki açılışta." }
    }
}
if ($changed -contains 'carlui') { 'Not: carlui.exe değişti; yeni sürüm bir sonraki açılışta çalışır.' }

# Köşe ayarı açıksa Program Files'taki kopya da yenilenir (yönetici izni sorar).
$corners = Join-Path $Dest 'carlui-corners.exe'
if ($changed -contains 'carlui-corners' -and (Test-Path "$env:ProgramFiles\CarlUI Corners\carlui-corners.exe")) {
    if ((Start-Process $corners '--stale' -Wait -PassThru -WindowStyle Hidden).ExitCode -eq 3) {
        try { [void](Start-Process $corners '--install' -Verb RunAs -Wait -PassThru) } catch { 'Uyarı: pencere köşeleri yenilenmedi; Ayarlar''dan kapatıp açın.' }
    }
}

# Eski kopyalar artık kilitli değilse temizlenir.
Get-ChildItem $Dest -Filter *.exe.t* | ForEach-Object { try { Remove-Item $_.FullName -Force } catch {} }
