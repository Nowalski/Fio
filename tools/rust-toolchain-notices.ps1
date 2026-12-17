function Get-FioRustNotices {
    $sysroot = & rustc --print sysroot
    if($LASTEXITCODE -or !$sysroot){throw 'Could not identify the compiling Rust toolchain'}
    $docs=Join-Path $sysroot 'share\doc\rust'
    $files=[ordered]@{
        'RUST-STDLIB-COPYRIGHT.html' = (Join-Path $docs 'COPYRIGHT-library.html')
        'RUST-LICENSE-APACHE.txt' = (Join-Path $docs 'licenses\Apache-2.0.txt')
        'RUST-LICENSE-MIT.txt' = (Join-Path $docs 'licenses\MIT.txt')
        'RUST-LLVM-EXCEPTION.txt' = (Join-Path $docs 'licenses\LLVM-exception.txt')
    }
    foreach($name in $files.Keys){
        $item=Get-Item -LiteralPath $files[$name]
        if($item.PSIsContainer -or $item.Length -eq 0 -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){
            throw "Missing or invalid compiler notice: $name"
        }
    }
    $files
}
