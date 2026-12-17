# Report the stable application version from the single locked Cargo manifest.
# Keep draft website versions and OS package versions out of the source of truth.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$manifest = (Resolve-Path -LiteralPath (Join-Path $root 'Cargo.toml')).Path
$metadata = & cargo metadata --offline --locked --no-deps --format-version 1 --manifest-path $manifest
if ($LASTEXITCODE) { throw 'Could not read the locked Fio Cargo manifest.' }
$projects = @((ConvertFrom-Json -InputObject ($metadata -join [Environment]::NewLine)).packages |
    Where-Object { $_.name -ceq 'fio-player' -and [IO.Path]::GetFullPath($_.manifest_path) -eq $manifest })
if ($projects.Count -ne 1) { throw 'Expected the one root fio-player package.' }
$version = $projects[0].version
if ($version -cnotmatch '^\d+\.\d+\.\d+$') { throw 'Expected a stable Fio version.' }
$version
