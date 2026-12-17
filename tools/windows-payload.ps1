function Get-FioPayloadPaths {
    param([string]$Root, [System.Collections.IDictionary]$Hashes)
    foreach($item in (Get-ChildItem -LiteralPath $Root -Force)){
        if($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
           $item.Name -cnotin $Hashes.Keys){throw "Unexpected staged item: $($item.Name)"}
    }
    foreach($name in $Hashes.Keys){
        if($name -cnotmatch '^[a-zA-Z0-9][a-zA-Z0-9+_.-]*$'){throw 'Unsafe payload basename'}
        $path=Join-Path $Root $name
        if((Get-FileHash -LiteralPath $path).Hash -ne $Hashes[$name]){throw "Staged payload hash differs: $name"}
        $path
    }
}
function Assert-FioZip {
    param([string]$Archive, [System.Collections.IDictionary]$Hashes)
    $zip=[IO.Compression.ZipFile]::OpenRead($Archive)
    try {
        $seen=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        foreach($entry in $zip.Entries){
            $name=$entry.FullName
            if($name -cnotin $Hashes.Keys -or !$seen.Add($name)){throw "Unexpected ZIP entry: $name"}
            $s=$entry.Open()
            try {
                if((Get-FileHash -InputStream $s).Hash -ne $Hashes[$name]){throw "ZIP entry hash differs: $name"}
            } finally { $s.Dispose() }
        }
        if($seen.Count -ne $Hashes.Count){throw 'Missing ZIP payload file'}
    } finally { $zip.Dispose() }
}
function Write-FioWixInclude {
    param([string]$Path, [System.Collections.IDictionary]$Hashes)
    $lines=@('<Include xmlns="http://wixtoolset.org/schemas/v4/wxs">')
    foreach($name in $Hashes.Keys){
        if($name -cnotmatch '^[a-zA-Z0-9][a-zA-Z0-9+_.-]*$'){throw 'Unsafe WiX payload basename'}
        $lines+=('  <Files Include="$(Payload)\'+$name+'" />')
    }
    $lines+= '</Include>'
    $lines | Set-Content -LiteralPath $Path -Encoding utf8NoBOM
}
