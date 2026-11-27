# Builds the Windows installer: target\installer\MarkdownWriter-<version>-setup.exe
#
#   powershell -ExecutionPolicy Bypass -File installer\build.ps1
#
# Needs Inno Setup 6 or later (https://jrsoftware.org/isinfo.php).

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# The version comes from Cargo.toml, so there is one place to change it.
$version = (Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
Write-Host "Markdown Writer $version"

cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

$iscc = Get-Command iscc -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $iscc) {
    $iscc = Get-ChildItem "${env:ProgramFiles}\Inno Setup*\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup*\ISCC.exe", "${env:LOCALAPPDATA}\Programs\Inno Setup*\ISCC.exe" -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (-not $iscc) { throw 'Inno Setup (ISCC.exe) was not found. Install it from https://jrsoftware.org/isinfo.php' }

& $iscc "/DAppVersion=$version" 'installer\markdown-writer.iss'
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }

Write-Host "Installer: $root\target\installer\MarkdownWriter-$version-setup.exe"
