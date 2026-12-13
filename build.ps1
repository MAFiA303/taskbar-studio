param([string]$OutputPath = (Join-Path $PSScriptRoot 'Taskbar Studio.exe'))

$ErrorActionPreference = 'Stop'

$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$compiler = Join-Path $framework 'csc.exe'
$wpf = Join-Path $framework 'WPF'
if (-not (Test-Path -LiteralPath $compiler)) {
    throw 'The Windows .NET Framework 4.x compiler was not found.'
}

$source = Join-Path $PSScriptRoot 'src'
$tapSource = Join-Path $source 'tap\backdrop_tap.rs'
$tapDll = Join-Path $source 'TaskbarBackdropTap.dll'
$rustc = Get-Command 'rustc.exe' -ErrorAction SilentlyContinue
if ($rustc -and (Test-Path -LiteralPath $tapSource)) {
    & $rustc.Source --crate-type cdylib -C opt-level=s -C lto=fat -C codegen-units=1 -C panic=abort -C strip=symbols `
        -C link-arg=-nostdlib -C link-arg=-Wl,-e,DllMain -C link-arg=-lkernel32 $tapSource -o $tapDll
    if ($LASTEXITCODE -ne 0) { throw 'TaskbarBackdropTap.dll could not be built.' }
    Remove-Item -LiteralPath (Join-Path $source 'libTaskbarBackdropTap.dll.a') -ErrorAction SilentlyContinue
} elseif (-not (Test-Path -LiteralPath $tapDll)) {
    throw 'TaskbarBackdropTap.dll is missing and rustc.exe was not found to build it.'
}

$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
$references = @(
    (Join-Path $framework 'System.dll')
    (Join-Path $framework 'System.Xml.dll')
    (Join-Path $wpf 'PresentationCore.dll')
    (Join-Path $wpf 'PresentationFramework.dll')
    (Join-Path $wpf 'WindowsBase.dll')
    (Join-Path $framework 'System.Xaml.dll')
)

$arguments = @('/nologo', '/noconfig', '/target:winexe', '/platform:x64', '/optimize+', "/out:$output")
$arguments += "/win32manifest:$(Join-Path $source 'app.manifest')"
$arguments += "/resource:$(Join-Path $source 'Studio.xaml'),Studio.xaml"
$arguments += "/resource:$(Join-Path $source 'mafium.ico'),Mafium.ico"
$arguments += "/resource:$tapDll,TaskbarBackdropTap.dll"
$arguments += "/win32icon:$(Join-Path $source 'mafium.ico')"
$arguments += $references | ForEach-Object { "/reference:$_" }
$arguments += Get-ChildItem -LiteralPath $source -Filter '*.cs' | ForEach-Object { $_.FullName }

& $compiler @arguments
if ($LASTEXITCODE -ne 0) { throw 'Taskbar Studio could not be built.' }
Write-Output $output
