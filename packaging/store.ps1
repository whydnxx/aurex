# Makes the package for the Microsoft Store: target\dist\Aurex-<version>-store.msix
# It isn't signed, so Windows won't install it. The Store signs it after the review.
param([switch]$Packed) # Only pack what release.ps1 already built
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$dist = "$root\target\dist"
if (-not $Packed) { & "$root\release.ps1" }

$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $kit) { throw 'The Windows SDK is missing (makeappx.exe).' }
function Invoke-Kit($tool) { $out = & "$($kit.DirectoryName)\$tool" @args; if ($LASTEXITCODE) { throw "$tool failed:`n$($out -join "`n")" } }

$program = Get-Item "$dist\release\aurex.exe"
$others = Get-ChildItem "$dist\release\build" -Recurse -Filter third-party.txt | Where-Object Length |
    Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $others) { throw 'third-party.txt is missing. Run this without -Packed.' }

# The Store refuses versions that start with 0, so Aurex 0.1.0 becomes 1.1.0.0 there, and 1.0.0 becomes 2.0.0.0.
$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$v = [version]$version
$store = "$($v.Major + 1).$($v.Minor).$($v.Build).0"

$files = "$dist\store"
if (Test-Path $files) { Remove-Item $files -Recurse -Force }
New-Item -ItemType Directory $files | Out-Null
Copy-Item $program $files
Copy-Item $others.FullName "$files\third-party.txt"
Copy-Item "$root\LICENSE" "$files\LICENSE.txt"
Copy-Item "$PSScriptRoot\images" $files -Recurse
$manifest = [IO.File]::ReadAllText("$PSScriptRoot\AppxManifest.xml")
if (-not $manifest.Contains('Version="0.0.0.0"')) { throw 'AppxManifest.xml has no place for the version.' }
[IO.File]::WriteAllText("$files\AppxManifest.xml", $manifest.Replace('Version="0.0.0.0"', "Version=`"$store`""))

# Lets Windows find the right image for each size.
$config = "$dist\priconfig.xml"
Invoke-Kit makepri.exe createconfig /cf $config /dq en-US /o
# Without this part everything stays in one resources.pri. Split files only work in a bundle.
$xml = [xml](Get-Content $config -Raw)
$split = $xml.SelectSingleNode('/resources/packaging')
if ($split) { [void]$split.ParentNode.RemoveChild($split); $xml.Save($config) }
Invoke-Kit makepri.exe new /pr $files /cf $config /mn "$files\AppxManifest.xml" /of "$files\resources.pri" /o
$package = "$dist\Aurex-$version-store.msix"
Invoke-Kit makeappx.exe pack /d $files /p $package /o
"$package (version $store in the Store)"
