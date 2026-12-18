# Builds the local Windows release candidate. This script never uploads,
# installs, fetches an opaque runtime, or initializes an update feed.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$RuntimeRoot,
    [switch]$Offline,
    [switch]$SkipInstaller,
    [string]$DemoRoot,
    [string]$OutputRoot = "dist",
    # Build the separate Nightly app (version <cargo>-nightly.N, its own MSI
    # identity, side by side with Stable) instead of Stable. 1..255.
    [ValidateRange(1,255)][int]$Nightly
)
$ErrorActionPreference='Stop'
$runtime=(Resolve-Path -LiteralPath $RuntimeRoot).Path
$dllDir=Join-Path $runtime 'runtime'
$receipt=Join-Path $runtime 'config\runtime-imports.json'
$notices=Join-Path $runtime 'config\THIRD-PARTY-LICENSES.txt'
$manifest=Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json -AsHashtable
. (Join-Path $PSScriptRoot 'validate-runtime-jpegxl.ps1')
. (Join-Path $PSScriptRoot 'windows-payload.ps1')
. (Join-Path $PSScriptRoot 'rust-toolchain-notices.ps1')
$null=Get-FioJpegXlBuildRecord -Config (Join-Path $runtime 'config') -Manifest $manifest
if($manifest.schema -ne 'fio-controlled-win64-runtime-v1') { throw 'Expected the audited Fio Windows runtime receipt.' }
if(!$manifest.files.Contains('libmpv-2.dll') -or !(Test-Path -LiteralPath $notices -PathType Leaf)){throw 'Missing runtime or notices.'}
$forbidden='59d68b9670699b30d2c3d47bd29b1856dbde92ade136fa57711413a5c3e07b10'
if($manifest.files['libmpv-2.dll'].sha256 -eq $forbidden){throw 'This legacy developer DLL cannot be used in a release.'}
$root=Split-Path $PSScriptRoot -Parent
$lockedVersion = & (Join-Path $PSScriptRoot 'release-version.ps1')
Push-Location -LiteralPath $root
$flags=$env:RUSTFLAGS
$encoded=$env:CARGO_ENCODED_RUSTFLAGS
$demo=if($DemoRoot){(Resolve-Path -LiteralPath $DemoRoot).Path}
$channel=$env:FIO_NIGHTLY_BUILD
$feed=$env:FIO_GITHUB_RELEASE_REPO
$key=$env:FIO_UPDATE_PUBLIC_KEY_HEX
$prebuiltNasm=$env:AWS_LC_SYS_PREBUILT_NASM
$noAsm=$env:AWS_LC_SYS_NO_ASM
try {
    $lock='runtime\win64\sources.json'
    if((Get-FileHash -LiteralPath $lock).Hash -ne $manifest.source_lock_sha256){
        # Older matching runtimes may record a CRLF checkout. Require its exact
        # hash and exact text after newline normalization, never looser JSON.
        $original=Join-Path $runtime 'config\source-lock-as-built.json'
        if(!(Test-Path -LiteralPath $original -PathType Leaf) -or
           (Get-FileHash -LiteralPath $original).Hash -ne $manifest.source_lock_sha256 -or
           [IO.File]::ReadAllText($original).Replace("`r`n","`n") -cne
             [IO.File]::ReadAllText((Resolve-Path -LiteralPath $lock).Path).Replace("`r`n","`n")){
            throw 'Runtime receipt does not match the frozen source lock.'
        }
    }
    foreach($name in $manifest.files.Keys){
        if($name -cnotmatch '^[a-z0-9][a-z0-9+_.-]*\.dll$') {throw "Invalid DLL name $name"}
        if((Get-FileHash -LiteralPath (Join-Path $dllDir $name)).Hash -ne $manifest.files[$name].sha256){
            throw "Runtime DLL hash differs: $name"
        }
    }
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    $env:CARGO_ENCODED_RUSTFLAGS=@('-C','target-feature=+crt-static','-C','link-arg=/Brepro','-C','link-arg=/PDBALTPATH:FioPlayer.pdb',"--remap-path-prefix=$root=FioSource","--remap-path-prefix=$env:USERPROFILE=UserBuild") -join [char]31
    Remove-Item Env:FIO_NIGHTLY_BUILD,Env:FIO_GITHUB_RELEASE_REPO,Env:FIO_UPDATE_PUBLIC_KEY_HEX -ErrorAction SilentlyContinue
    if($Nightly){$env:FIO_NIGHTLY_BUILD=[string]$Nightly}
    $expectedVersion=if($Nightly){"$lockedVersion-nightly.$Nightly"}else{$lockedVersion}
    if(!(Get-Command -Name nasm.exe -ErrorAction SilentlyContinue)){throw 'NASM is required to assemble the update verifier from source.'}
    $env:AWS_LC_SYS_PREBUILT_NASM='0'
    Remove-Item Env:AWS_LC_SYS_NO_ASM -ErrorAction SilentlyContinue
    $argv=@('build','--release','--locked','--bin','FioPlayer')
    if($Offline){$argv+='--offline'}
    cargo @argv
    if($LASTEXITCODE){throw 'Build failed.'}
    $exe=(Resolve-Path -LiteralPath 'target\release\FioPlayer.exe').Path
    $version=(Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
    if($version -cne $expectedVersion){throw 'Executable and expected release versions differ.'}
    $name="Fio-$version-win64"
    $dist=New-Item -ItemType Directory -Path $OutputRoot -Force
    $dest=Join-Path $dist.FullName $name
    $archive=Join-Path $dist.FullName "$name-Portable.zip"
    $installer=Join-Path $dist.FullName "Fio-$version-Setup-x64.msi"
    if((Test-Path -LiteralPath $dest) -or (Test-Path -LiteralPath $archive) -or (Test-Path -LiteralPath $installer)){
        throw 'Use a fresh release staging directory; this script never overwrites a prior build.'
    }
    New-Item -ItemType Directory -Path $dest | Out-Null
    $files=[ordered]@{
        'FioPlayer.exe'=$exe
        'LICENSE'='LICENSE'
        'THIRD_PARTY.md'='THIRD_PARTY.md'
        'THIRD-PARTY-LICENSES.txt'=$notices
        'RUNTIME-MANIFEST.json'=$receipt
        'QUICKSTART.md'='QUICKSTART.md'
        'Fio-Cinema.cube'='assets\Fio-Cinema.cube'
    }
    $rustNotices=Get-FioRustNotices
    foreach($n in $rustNotices.Keys){$files[$n]=$rustNotices[$n]}
    foreach($dll in $manifest.files.Keys){$files[$dll]=Join-Path $dllDir $dll}
    if($demo){
        foreach($item in @(@('Amber','A'),@('Lunar','B'))){
            $clip=Join-Path $demo ($item[0]+'.mp4')
            $record=Get-Content -LiteralPath (Join-Path $demo ($item[0]+'.json')) -Raw | ConvertFrom-Json
            if((Get-FileHash -LiteralPath $clip).Hash -ne $record.sha256){throw 'Unverified procedural demo clip.'}
            $files[('Fio-Demo-'+$item[1]+'.mp4')]=$clip
        }
    }
    $hashes=[ordered]@{}
    foreach($n in $files.Keys){
        $copied=Join-Path $dest $n
        Copy-Item -LiteralPath $files[$n] -Destination $copied
        $hashes[$n]=(Get-FileHash -LiteralPath $copied).Hash
    }
    $sums=Join-Path $dest 'SHA256SUMS.txt'
    $(foreach($n in $hashes.Keys){$hashes[$n].ToLowerInvariant()+"  $n"}) |
        Set-Content -LiteralPath $sums -Encoding ascii
    $hashes['SHA256SUMS.txt']=(Get-FileHash -LiteralPath $sums).Hash
    $paths=@(Get-FioPayloadPaths -Root $dest -Hashes $hashes)
    Compress-Archive -LiteralPath $paths -DestinationPath $archive -CompressionLevel Optimal
    Assert-FioZip -Archive $archive -Hashes $hashes
    if(!$SkipInstaller){
        $scratch=New-Item -ItemType Directory -Path 'artifacts\wix' -Force
        $icon=Get-ChildItem -LiteralPath 'target\release\build' -Filter fio.ico -File -Recurse |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if(!$icon){throw 'Versioned Fio icon missing.'}
        python installer\artwork.py $icon.FullName $scratch.FullName --track $(if($Nightly){'Nightly'}else{'Stable'})
        if($LASTEXITCODE){throw 'Installer artwork failed'}
        $terms=[IO.File]::ReadAllText((Resolve-Path -LiteralPath 'LICENSE').Path)
        $rtf=Join-Path $scratch.FullName 'license.rtf'
        [IO.File]::WriteAllText($rtf,'{\rtf1\ansi {\fonttbl{\f0 Segoe UI;}}\f0\fs18 ' + $terms.Replace('\','\\').Replace('{','\{').Replace('}','\}').Replace([string][char]13,'').Replace([string][char]10,'\line ') + '}')
        $include=Join-Path $scratch.FullName 'payload-allowlist.wxi'
        Write-FioWixInclude -Path $include -Hashes $hashes
        $null=Get-FioPayloadPaths -Root $dest -Hashes $hashes
        $src=(Resolve-Path -LiteralPath 'installer\Fio.wxs').Path
        Push-Location -LiteralPath $scratch.FullName
        try {
            $ext='WixToolset.UI.wixext/5.0.2'
            if(!(Test-Path -LiteralPath '.wix\extensions\WixToolset.UI.wixext\5.0.2')){
                if($Offline){throw 'WiX UI extension must already be present for offline packaging.'}
                wix extension add $ext
                if($LASTEXITCODE){throw 'WiX UI extension could not be installed into the local build cache.'}
            }
            # Must match installer/msi_identity.py and src/update_install.rs.
            $identity=if($Nightly){
                $parts=$lockedVersion.Split('.')
                if([int]$parts[2] -gt 255){throw 'Nightly needs a patch version of 255 or less.'}
                @("FioVersion=$($parts[0]).$($parts[1]).$([int]$parts[2]*256+$Nightly)","FioDisplayVersion=$version",
                  'InstallName=Fio Player Nightly','UpgradeId=3265DA00-447C-47B0-887F-472D8A4C0D94',
                  'ShortcutId=5E1A9C2B-7D43-4F6E-9B08-2C61D4A7F3E9','InstallerKey=Software\FioProject\InstallerNightly',
                  'FioOpenWithId=FioPlayer.Nightly.Media')
            }else{
                @("FioVersion=$version",'InstallName=Fio Player','UpgradeId=78702A5F-D676-4456-82F0-F3A265E049AE',
                  'ShortcutId=AB7A233D-AB95-417F-8F19-0E2F0786C40D','InstallerKey=Software\FioProject\Installer')
            }
            $defines=@($identity | ForEach-Object { '-d'; $_ })
            wix build $src -arch x64 -ext $ext @defines -d "Payload=$dest" -d "PayloadAllowlist=$include" -d "LicenseRTF=$rtf" -d "FioIcon=$($icon.FullName)" -d "Banner=$($scratch.FullName)\banner.bmp" -d "Dialog=$($scratch.FullName)\dialog.bmp" -o $installer -pdb (Join-Path $scratch.FullName 'setup.wixpdb')
            if($LASTEXITCODE){throw 'Windows Installer build failed.'}
        } finally {Pop-Location}
        Get-FileHash -LiteralPath $installer
    }
    Get-FileHash -LiteralPath $archive
    Get-FileHash -LiteralPath (Join-Path $dest 'FioPlayer.exe')
} finally {
    $env:RUSTFLAGS=$flags
    $env:CARGO_ENCODED_RUSTFLAGS=$encoded
    $env:FIO_NIGHTLY_BUILD=$channel
    $env:FIO_GITHUB_RELEASE_REPO=$feed
    $env:FIO_UPDATE_PUBLIC_KEY_HEX=$key
    $env:AWS_LC_SYS_PREBUILT_NASM=$prebuiltNasm
    $env:AWS_LC_SYS_NO_ASM=$noAsm
    Pop-Location
}
