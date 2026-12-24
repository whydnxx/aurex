# Tests Aurex and makes its Windows setup: target\dist\Aurex-<version>-setup.exe
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Invoke-Cargo { & cargo @args; if ($LASTEXITCODE) { throw "cargo $($args[0]) failed" } }

Invoke-Cargo test --workspace --locked

# The C runtime goes inside, because a fresh Windows doesn't have it. The builder's own folders stay
# out of the program: Rust otherwise writes them into every error message.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$sep = [char]0x1f
$env:CARGO_ENCODED_RUSTFLAGS = @('-Ctarget-feature=+crt-static', "--remap-path-prefix=$HOME=~",
    "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$PSScriptRoot=aurex") -join $sep
$dist = "$PSScriptRoot\target\dist"
$payload = "$dist\payload"
$common = @('--release', '--locked', '--target-dir', $dist)
try {
    Remove-Item Env:AUREX_PAYLOAD -ErrorAction SilentlyContinue
    Invoke-Cargo build @common -p aurex-app
    Invoke-Cargo build @common -p aurex-setup --bin uninstall
    New-Item -ItemType Directory -Force $payload | Out-Null
    Copy-Item "$dist\release\aurex.exe", "$dist\release\uninstall.exe" $payload
    $env:AUREX_PAYLOAD = $payload
    Invoke-Cargo build @common -p aurex-setup --bin setup
} finally {
    Remove-Item Env:AUREX_PAYLOAD, Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
}

# What must not be in a release.
$never = @([regex]::Escape($HOME), [regex]::Escape($HOME.Replace('\', '/')), '(?i)pawnio', '(?i)VCRUNTIME\d+\.dll')
$latin = [Text.Encoding]::GetEncoding(28591)
foreach ($f in 'aurex.exe', 'uninstall.exe', 'setup.exe') {
    $bytes = [IO.File]::ReadAllBytes("$dist\release\$f")
    foreach ($text in $latin.GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes)) {
        foreach ($n in $never) { if ($text -match $n) { throw "$f contains '$($Matches[0])'" } }
    }
}

$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$setup = "$dist\Aurex-$version-setup.exe"
Copy-Item "$dist\release\setup.exe" $setup -Force
Get-FileHash $setup -Algorithm SHA256 | Format-List Path, Hash
