param(
    [string]$OutputPath,
    [ValidateSet('x64', 'arm64')][string]$Architecture = 'x64',
    [string]$LlvmMingwBin
)

$ErrorActionPreference = 'Stop'

$rustc = Get-Command 'rustc.exe' -ErrorAction SilentlyContinue
$cargo = Get-Command 'cargo.exe' -ErrorAction SilentlyContinue
if (-not $rustc -or -not $cargo) {
    throw 'Rust (rustc.exe and cargo.exe) is required to build Taskbar Studio.'
}

$source = Join-Path $PSScriptRoot 'src'
$tapSource = Join-Path $source 'tap\backdrop_tap.rs'
$tapDll = Join-Path $source 'TaskbarBackdropTap.dll'
$built = Join-Path $PSScriptRoot 'target\release\taskbar-studio.exe'
$rustArgs = @()
$cargoArgs = @()
if ($Architecture -eq 'arm64') {
    $target = 'aarch64-pc-windows-gnullvm'
    # Keep LLVM-MinGW off the host PATH so Cargo can still build build.rs with Rust's x64 GCC.
    if (-not $LlvmMingwBin) {
        throw 'Pass -LlvmMingwBin with the LLVM-MinGW bin directory to build for ARM64.'
    }
    $linker = (Resolve-Path -LiteralPath (Join-Path $LlvmMingwBin 'aarch64-w64-mingw32-clang.exe')).Path
    $rustArgs = @('--target', $target, '-C', "linker=$linker", '-C', 'link-arg=-Qunused-arguments')
    $cargoArgs = @('--target', $target, '--config', "target.$target.linker='$linker'")
    $tapDll = Join-Path $source 'TaskbarBackdropTap.arm64.dll'
    $built = Join-Path $PSScriptRoot "target\$target\release\taskbar-studio.exe"
    if (-not $OutputPath) { $OutputPath = Join-Path $PSScriptRoot 'Taskbar Studio ARM64.exe' }
}
if (-not $OutputPath) { $OutputPath = Join-Path $PSScriptRoot 'Taskbar Studio.exe' }

# 1. Build the embedded -nostdlib Windows XAML backdrop tap DLL
& $rustc.Source @rustArgs --crate-type cdylib -C opt-level=s -C lto=fat -C codegen-units=1 -C panic=abort -C strip=symbols `
    -C link-arg=-nostdlib -C link-arg=-Wl,-e,DllMain -C link-arg=-lkernel32 $tapSource -o $tapDll
if ($LASTEXITCODE -ne 0) { throw 'TaskbarBackdropTap.dll could not be built.' }
Remove-Item -LiteralPath (Join-Path $source ('lib' + [IO.Path]::GetFileName($tapDll) + '.a')) -ErrorAction SilentlyContinue

# 2. Build the zero-dependency pure-Rust release executable
Push-Location $PSScriptRoot
try {
    & $cargo.Source build --release @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw 'Taskbar Studio release build failed.' }
}
finally {
    Pop-Location
}

& (Join-Path $PSScriptRoot 'tests\portable.ps1') -Architecture $Architecture -Executable $built -Tap $tapDll
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
Copy-Item -LiteralPath $built -Destination $output -Force
Write-Output $output
