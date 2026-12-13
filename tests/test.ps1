$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    & cargo.exe test
    if ($LASTEXITCODE -ne 0) { throw 'Rust application tests failed.' }
}
finally {
    Pop-Location
}

$source = Join-Path $root 'src\tap\backdrop_tap.rs'
$output = Join-Path ([IO.Path]::GetTempPath()) ('TaskbarStudio.NativeTests.' + [Guid]::NewGuid().ToString('N') + '.exe')
try {
    & rustc.exe --edition 2021 --test $source -o $output
    if ($LASTEXITCODE -ne 0) { throw 'Native tap test compilation failed.' }
    & $output
    if ($LASTEXITCODE -ne 0) { throw 'Native tap regression tests failed.' }
}
finally {
    if (Test-Path -LiteralPath $output) { Remove-Item -LiteralPath $output }
}
