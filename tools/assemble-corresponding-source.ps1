# Generates an archive of the app and exact already obtained source inputs.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$RuntimeRoot,[string]$Version,[string]$OutputRoot = "dist")
$ErrorActionPreference='Stop'
$lockedVersion = & (Join-Path $PSScriptRoot 'release-version.ps1')
if($Version -and $Version -cne $lockedVersion){throw 'Requested source archive version differs from Cargo.toml.'}
$Version = $lockedVersion
$runtime=(Resolve-Path -LiteralPath $RuntimeRoot).Path
$config=Join-Path $runtime 'config'
$manifest=Get-Content -LiteralPath (Join-Path $config 'runtime-imports.json') -Raw | ConvertFrom-Json -AsHashtable
if($manifest.schema -cne 'fio-controlled-win64-runtime-v1'){throw 'Expected the audited Windows runtime receipt.'}
. (Join-Path $PSScriptRoot 'validate-runtime-jpegxl.ps1')
. (Join-Path $PSScriptRoot 'rust-toolchain-notices.ps1')
$jxl=Get-FioJpegXlBuildRecord -Config $config -Manifest $manifest
$tree=git rev-parse HEAD
if($LASTEXITCODE -or (git status --porcelain --untracked-files=normal)){throw 'Launch source must be committed and clean'}
$work=New-Item -ItemType Directory -Force -Path ('artifacts\source-'+[guid]::NewGuid().ToString('N').Substring(0,8))
$top=New-Item -ItemType Directory -Path (Join-Path $work.FullName "Fio-$Version-Corresponding-Source")
$app=New-Item -ItemType Directory -Path (Join-Path $top.FullName 'app')
$snap=Join-Path $work.FullName 'source.tar'
git archive --format=tar -o $snap $tree
if($LASTEXITCODE){throw 'Git source archive failed'}
tar -xf $snap -C $app.FullName
if($LASTEXITCODE){throw 'Git source extraction failed'}
$vendor=(Resolve-Path -LiteralPath (Join-Path $runtime 'cargo-vendor')).Path
Copy-Item -LiteralPath $vendor -Destination (Join-Path $app.FullName 'vendor') -Recurse
$cargo=New-Item -ItemType Directory -Path (Join-Path $app.FullName '.cargo') -Force
@"
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
"@ | Set-Content -LiteralPath (Join-Path $cargo.FullName 'config.toml') -Encoding utf8NoBOM
$cache=Join-Path $runtime '.downloads'
$inputs=New-Item -ItemType Directory -Path (Join-Path $top.FullName 'runtime-source-cache')
foreach($unit in (Get-Content -LiteralPath 'runtime\win64\sources.json' -Raw | ConvertFrom-Json)){
    $file=Join-Path $cache $unit.file
    if((Get-FileHash -LiteralPath $file).Hash -ne $unit.sha256){throw "Source hash mismatch: $($unit.file)"}
    Copy-Item -LiteralPath $file -Destination (Join-Path $inputs.FullName $unit.file)
}
Copy-Item -LiteralPath (Join-Path $runtime 'compiler-sources') -Destination (Join-Path $top.FullName 'compiler-source-packages') -Recurse
Copy-Item -LiteralPath (Join-Path $runtime 'compiler-notices') -Destination (Join-Path $top.FullName 'compiler-package-notices') -Recurse
$record=New-Item -ItemType Directory -Path (Join-Path $top.FullName 'build-record')
foreach($n in @('config.h','config_components.h','config.mak','config.log','container-packages.txt',
    'windows-compiler.txt','cross.ini','ffmpeg-pgp.txt','runtime-imports.json','THIRD-PARTY-LICENSES.txt')){
    Copy-Item -LiteralPath (Join-Path $config $n) -Destination (Join-Path $record.FullName $n)
}
$rustNotices=Get-FioRustNotices
foreach($n in $rustNotices.Keys){
    Copy-Item -LiteralPath $rustNotices[$n] -Destination (Join-Path $record.FullName $n)
}
if ($jxl) { Copy-Item -LiteralPath $jxl -Destination $record.FullName }
$original=Join-Path $config 'source-lock-as-built.json'
if(Test-Path -LiteralPath $original -PathType Leaf){
    Copy-Item -LiteralPath $original -Destination (Join-Path $record.FullName 'source-lock-as-built.json')
}
foreach($meta in (Get-ChildItem -LiteralPath $config -File -Filter '*-options.json')){
    Copy-Item -LiteralPath $meta.FullName -Destination (Join-Path $record.FullName $meta.Name)
}
Set-Content -LiteralPath (Join-Path $top.FullName 'FIO-COMMIT.txt') -Value $tree -Encoding ascii
@(
    'Application build tools:'
    (rustc -vV)
    (cargo -V)
    ('WiX: '+(wix --version))
    ('NASM: '+(nasm -v))
    'Rust target: x86_64-pc-windows-msvc; static CRT; release flags in app/tools/build-windows-release.ps1.'
) | Set-Content -LiteralPath (Join-Path $record.FullName 'application-toolchain.txt') -Encoding utf8NoBOM
"Start in app/docs/runtime-build.md. app is the exact release source and offline Cargo closure. The archive also contains all pinned runtime sources, compiler-runtime sources, build records, and notices." |
    Set-Content -LiteralPath (Join-Path $top.FullName 'README.txt') -Encoding utf8NoBOM
$dist=New-Item -ItemType Directory -Path $OutputRoot -Force
$out=Join-Path $dist.FullName "Fio-$Version-Corresponding-Source.zip"
if(Test-Path -LiteralPath $out){throw 'Source ZIP already exists'}
tar -a -cf $out -C $work.FullName $top.Name
if($LASTEXITCODE){throw 'Complete corresponding-source ZIP generation failed'}
Get-FileHash -LiteralPath $out
