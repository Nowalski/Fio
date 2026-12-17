# Fail-closed gate shared by both package and source-archive builders.
function Get-FioJpegXlBuildRecord {
    param([string]$Config, [System.Collections.IDictionary]$Manifest)
    if ($Manifest.jpegxl_still_decoder -ne $true) {
        if ($Manifest.jpegxl_config_sha256) {throw 'Unexpected JPEG XL build-record digest on a runtime without JPEG XL.'}
        return
    }
    $record = Join-Path $Config 'jpegxl-config.json'
    if ($Manifest.jpegxl_config_sha256 -cnotmatch '^[a-f0-9]{64}$' -or
        !(Test-Path -LiteralPath $record -PathType Leaf) -or
        (Get-FileHash -LiteralPath $record).Hash.ToLowerInvariant() -cne $Manifest.jpegxl_config_sha256) {
        throw 'Missing or changed JPEG XL CMake build record. Re-collect from the exact build state.'
    }
    $body = Get-Content -LiteralPath $record -Raw | ConvertFrom-Json -AsHashtable
    if ($body.schema -cne 'fio-jpegxl-cmake-build-v1' -or $body.profile.CMAKE_SYSTEM_NAME -cne 'Windows' -or
        $body.profile.CMAKE_SYSTEM_PROCESSOR -cne 'x86_64' -or
        $body.switches.PROVISION_DEPENDENCIES -ne $false -or $body.switches.JPEGXL_ENABLE_SKCMS -ne $true) {
        throw 'The JPEG XL build record is not the reviewed Windows offline profile.'
    }
    return $record
}
