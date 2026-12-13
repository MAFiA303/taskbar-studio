param([string]$OutputPath = (Join-Path $PSScriptRoot 'Taskbar Studio.exe'))

$ErrorActionPreference = 'Stop'

$rustc = Get-Command 'rustc.exe' -ErrorAction SilentlyContinue
$cargo = Get-Command 'cargo.exe' -ErrorAction SilentlyContinue
if (-not $rustc -or -not $cargo) {
    throw 'Rust (rustc.exe and cargo.exe, x86_64-pc-windows-gnu) is required to build Taskbar Studio.'
}

$source = Join-Path $PSScriptRoot 'src'
$tapSource = Join-Path $source 'tap\backdrop_tap.rs'
$tapDll = Join-Path $source 'TaskbarBackdropTap.dll'

# 1. Build the embedded -nostdlib Windows XAML backdrop tap DLL
& $rustc.Source --crate-type cdylib -C opt-level=s -C lto=fat -C codegen-units=1 -C panic=abort -C strip=symbols `
    -C link-arg=-nostdlib -C link-arg=-Wl,-e,DllMain -C link-arg=-lkernel32 $tapSource -o $tapDll
if ($LASTEXITCODE -ne 0) { throw 'TaskbarBackdropTap.dll could not be built.' }
Remove-Item -LiteralPath (Join-Path $source 'libTaskbarBackdropTap.dll.a') -ErrorAction SilentlyContinue

# 2. Build the zero-dependency pure-Rust release executable
Push-Location $PSScriptRoot
try {
    & $cargo.Source build --release
    if ($LASTEXITCODE -ne 0) { throw 'Taskbar Studio release build failed.' }
}
finally {
    Pop-Location
}

$built = Join-Path $PSScriptRoot 'target\release\taskbar-studio.exe'
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
Copy-Item -LiteralPath $built -Destination $output -Force
Write-Output $output
