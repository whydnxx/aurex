# Tests the driver's rules, builds it, and checks the file. Loads and installs nothing.
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    cargo test -p aurex-lights-core
    if ($LASTEXITCODE) { throw 'the tests failed' }
    cargo build --release -p aurex-lights
    if ($LASTEXITCODE) { throw 'the build failed' }

    $sys = 'target\release\aurex-lights.sys'
    Copy-Item 'target\release\aurex-lights.exe' $sys -Force

    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $dumpbin = & $vswhere -products * -latest -find 'VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe' | Select-Object -Last 1
    if (-not $dumpbin) { throw 'dumpbin was not found, so the file is unchecked' }

    $dlls = & $dumpbin /nologo /imports $sys | Select-String '^\s+(\S+\.(dll|exe|sys))\s*$' | ForEach-Object { $_.Matches[0].Groups[1].Value.ToLower() }
    $odd = $dlls | Where-Object { $_ -notin 'ntoskrnl.exe', 'hal.dll' }
    if (-not $dlls -or $odd) { throw "a driver can only load the kernel's own files, this one wants: $odd" }

    # A name the kernel doesn't have would keep the driver from loading.
    $has = @{}
    foreach ($file in 'ntoskrnl.exe', 'hal.dll') {
        & $dumpbin /nologo /exports "$env:SystemRoot\System32\$file" | Select-String '^\s+\d+\s+[0-9A-F]+\s+(?:[0-9A-F]{8}\s+)?(\w+)' |
            ForEach-Object { $has[$_.Matches[0].Groups[1].Value] = $true }
    }
    $wanted = @(& $dumpbin /nologo /imports $sys | Select-String '^\s{20,}[0-9A-F]+ ([A-Za-z]\w+)$' | ForEach-Object { $_.Matches[0].Groups[1].Value })
    $missing = $wanted | Where-Object { -not $has[$_] }
    if (-not $wanted -or $missing) { throw "the kernel has no: $missing" }
    "$($wanted.Count) kernel functions used, all present"

    $headers = (& $dumpbin /nologo /headers $sys) -join "`n"
    if ($headers -notmatch '\(Native\)|subsystem \(Native\)') { throw 'not built as a driver' }
    foreach ($section in $headers -split 'SECTION HEADER' | Select-Object -Skip 1) {
        if ($section -match 'Execute' -and $section -match 'Write') { throw 'a section is both writable and executable' }
    }
    Get-Item $sys | Select-Object FullName, Length
    Get-FileHash $sys | Select-Object Algorithm, Hash
} finally {
    Pop-Location
}
