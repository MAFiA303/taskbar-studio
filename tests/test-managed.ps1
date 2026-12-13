param([ValidatePattern('\.png$')][string]$PreviewPath)

$ErrorActionPreference = 'Stop'

$source = Join-Path (Split-Path -Parent $PSScriptRoot) 'src'
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$compiler = Join-Path $framework 'csc.exe'
$output = Join-Path ([IO.Path]::GetTempPath()) ('TaskbarStudio.ManagedTests.' + [Guid]::NewGuid().ToString('N') + '.exe')

$arguments = @(
    '/nologo', '/noconfig', '/target:exe', '/platform:x64', '/main:TaskbarStudio.ManagedTests', "/out:$output"
    "/resource:$(Join-Path $source 'Studio.xaml'),Studio.xaml"
    "/resource:$(Join-Path $source 'mafium.ico'),Mafium.ico"
)
$references = 'System.dll', 'System.Xml.dll', 'System.Xaml.dll',
    'WPF\PresentationCore.dll', 'WPF\PresentationFramework.dll', 'WPF\WindowsBase.dll'
$arguments += $references | ForEach-Object { "/reference:$(Join-Path $framework $_)" }
$arguments += Get-ChildItem -LiteralPath $source -Filter '*.cs' -File | ForEach-Object { $_.FullName }
$arguments += Join-Path $PSScriptRoot 'ManagedTests.cs'

try {
    & $compiler @arguments
    if ($LASTEXITCODE -ne 0) { throw 'Managed test compilation failed.' }
    if ($PreviewPath) {
        $preview = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PreviewPath)
        & $output $preview
    } else {
        & $output
    }
    if ($LASTEXITCODE -ne 0) { throw 'Managed regression tests failed.' }
}
finally {
    if (Test-Path -LiteralPath $output) { Remove-Item -LiteralPath $output }
}
