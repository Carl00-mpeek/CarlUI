# Yerelde CI'ın yaptığını yapar: testler + clippy (-D warnings), release.
# cargo PATH'te değilse %USERPROFILE%\.cargo\bin eklenir; MSVC bağlayıcısını
# rustup kendisi bulur (VS Build Tools kurulu olmalı).
#
#   .\tools\check.ps1                      # tüm çalışma alanı: test + clippy
#   .\tools\check.ps1 -Crate carlui-spotify  # yalnızca bir crate
#   .\tools\check.ps1 -NoTest              # yalnızca clippy
#   .\tools\check.ps1 -NoClippy            # yalnızca testler
#   .\tools\check.ps1 -Locked              # Cargo.lock değişmesin (CI gibi)
param(
    [string]$Crate,
    [switch]$NoTest,
    [switch]$NoClippy,
    [switch]$Locked
)
# 'Stop' yok: PowerShell 5.1'de cargo'nun stderr'e yazdığı ilerleme satırları
# yönlendirilince hata sayılır. Başarı çıkış koduyla denetlenir.
$root = Split-Path $PSScriptRoot -Parent

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    $bin = Join-Path $env:USERPROFILE '.cargo\bin'
    if (-not (Test-Path (Join-Path $bin 'cargo.exe'))) { throw "cargo bulunamadı; Rust'ı rustup ile kur." }
    $env:Path = "$bin;$env:Path"
}

# [string[]]: tek öğeli dizi `if` içinden düz metin olarak çıkar; @splat onu
# harf harf geçirirdi.
[string[]]$scope = if ($Crate) { '-p', $Crate } else { '--workspace' }
[string[]]$lock = if ($Locked) { '--locked' } else { @() }

Push-Location $root
try {
    $t = [Diagnostics.Stopwatch]::StartNew()
    if (-not $NoTest) {
        cargo test @scope --release @lock
        if ($LASTEXITCODE) { throw "testler başarısız" }
    }
    if (-not $NoClippy) {
        cargo clippy @scope --all-targets --release @lock -- -D warnings
        if ($LASTEXITCODE) { throw "clippy başarısız" }
    }
    "Tamam ($([int]$t.Elapsed.TotalSeconds) sn)."
} finally { Pop-Location }
