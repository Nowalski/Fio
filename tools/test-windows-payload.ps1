$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'windows-payload.ps1')
$root=Join-Path ([IO.Path]::GetTempPath()) ("fio-pack-"+[guid]::NewGuid())
$stage=Join-Path $root 'stage'
New-Item -ItemType Directory -Path $stage | Out-Null
$approved=Join-Path $stage 'LICENSE'
Set-Content -LiteralPath $approved -Value 'approved text'
$hash=[ordered]@{ LICENSE=(Get-FileHash -LiteralPath $approved).Hash }
function MustReject($run) {
    $rejected=$false
    try { & $run } catch { $rejected=$true }
    if(!$rejected){throw 'Invalid payload was accepted'}
}
$zip=Join-Path $root 'test.zip'
Compress-Archive -LiteralPath @(Get-FioPayloadPaths $stage $hash) -DestinationPath $zip
Assert-FioZip $zip $hash
$unexpected=Join-Path $stage 'private.txt'
Set-Content -LiteralPath $unexpected -Value 'synthetic accidentally staged file'
MustReject { Get-FioPayloadPaths $stage $hash }
$expanded=Join-Path $root 'bad.zip'
Compress-Archive -LiteralPath $approved,$unexpected -DestinationPath $expanded
MustReject { Assert-FioZip $expanded $hash }
Set-Content -LiteralPath $approved -Value 'changed license'
MustReject { Get-FioPayloadPaths $stage $hash }
$tampered=Join-Path $root 'tampered.zip'
Compress-Archive -LiteralPath $approved -DestinationPath $tampered
MustReject { Assert-FioZip $tampered $hash }
$include=Join-Path $root 'payload.wxi'
Write-FioWixInclude $include $hash
[xml]$xml=Get-Content -LiteralPath $include -Raw
if($xml.Include.Files.Include -cne '$(Payload)\LICENSE'){throw 'WiX exact filename missing'}
MustReject { Write-FioWixInclude $include ([ordered]@{'*.dll'='unused'}) }
Write-Output 'PASS: exact ZIP, excluded staging extras, rejected ZIP extras/content changes, exact WiX filename, rejected wildcard.'
