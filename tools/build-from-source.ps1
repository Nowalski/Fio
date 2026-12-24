# Explicit local runtime only. This script never downloads a media DLL,
# bundles it for redistribution, installs an application, or changes your PATH.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$RuntimeDll,
    [string]$RuntimeNotices,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
if (!(Get-Command nasm.exe -ErrorAction SilentlyContinue)) {
    throw 'The Windows update verifier requires NASM. Install NASM for Windows, add its folder to PATH and check nasm -v before building.'
}
$runtime=(Resolve-Path -LiteralPath $RuntimeDll).Path
if ((Split-Path -Leaf $runtime) -ne 'libmpv-2.dll' -or !(Test-Path -LiteralPath $runtime -PathType Leaf)) {
    throw 'Expected a trusted x64 libmpv-2.dll. See the Windows build guide.'
}
$notices=if ($RuntimeNotices) {(Resolve-Path -LiteralPath $RuntimeNotices).Path}
$repo=Split-Path $PSScriptRoot -Parent
Push-Location -LiteralPath $repo
$priorTrack=$env:FIO_NIGHTLY_BUILD
try {
    Remove-Item Env:FIO_NIGHTLY_BUILD -ErrorAction SilentlyContinue
    $cargoArgs=@('build','--release','--locked','--bin','FioPlayer')
    if ($Offline) { $cargoArgs += '--offline' }
    cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw 'Fio build failed.' }
    $destination=New-Item -ItemType Directory -Path 'dist\Fio-SourceBuild' -Force
    $files=[ordered]@{
        'FioPlayer.exe'='target\release\FioPlayer.exe'
        'libmpv-2.dll'=$runtime
        'LICENSE'='LICENSE'
        'THIRD_PARTY.md'='THIRD_PARTY.md'
        'TINY-SKIA-LICENSE.txt'='docs\TINY-SKIA-LICENSE.txt'
        'QUICKSTART.md'='QUICKSTART.md'
        'Fio-Cinema.cube'='assets\Fio-Cinema.cube'
    }
    if ($notices) { $files['RUNTIME-NOTICES.txt']=$notices }
    foreach ($name in $files.Keys) {
        $source=(Resolve-Path -LiteralPath $files[$name]).Path
        $dest=Join-Path $destination.FullName $name
        if ($source -ne $dest) { Copy-Item -LiteralPath $source -Destination $dest -Force }
    }
    Write-Output (Join-Path $destination.FullName 'FioPlayer.exe')
} finally {
    $env:FIO_NIGHTLY_BUILD=$priorTrack
    Pop-Location
}
