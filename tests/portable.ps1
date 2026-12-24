param(
    [Parameter(Mandatory)][ValidateSet('x64', 'arm64')][string]$Architecture,
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$Tap
)

$ErrorActionPreference = 'Stop'
$machine = if ($Architecture -eq 'arm64') { 0xAA64 } else { 0x8664 }

function Test-PortableImage([byte[]]$Bytes, [string]$Path, [bool]$IsDll) {
    $pe = [BitConverter]::ToInt32($Bytes, 0x3C)
    if ([BitConverter]::ToUInt16($Bytes, 0) -ne 0x5A4D -or
        [BitConverter]::ToUInt32($Bytes, $pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($Bytes, $pe + 4) -ne $machine -or
        [bool]([BitConverter]::ToUInt16($Bytes, $pe + 22) -band 0x2000) -ne $IsDll) {
        throw "Expected a native $Architecture image at $Path"
    }
}

$dll = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Tap).Path)
$exe = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Executable).Path)
Test-PortableImage $dll $Tap $true
Test-PortableImage $exe $Executable $false
# A one-to-one byte mapping lets us search the portable EXE without loading either image.
$encoding = [Text.Encoding]::GetEncoding(28591)
if ($encoding.GetString($exe).IndexOf($encoding.GetString($dll), [StringComparison]::Ordinal) -lt 0) {
    throw "The $Architecture executable does not embed the freshly built taskbar library."
}
