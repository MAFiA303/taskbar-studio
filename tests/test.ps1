$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot 'test-managed.ps1')

$source = Join-Path (Split-Path -Parent $PSScriptRoot) 'src\tap\backdrop_tap.rs'
$output = Join-Path ([IO.Path]::GetTempPath()) ('TaskbarStudio.NativeTests.' + [Guid]::NewGuid().ToString('N') + '.exe')
try {
    & rustc.exe --edition 2021 --test $source -o $output
    if ($LASTEXITCODE -ne 0) { throw 'Native test compilation failed.' }
    & $output
    if ($LASTEXITCODE -ne 0) { throw 'Native regression tests failed.' }
}
finally {
    if (Test-Path -LiteralPath $output) { Remove-Item -LiteralPath $output }
}
