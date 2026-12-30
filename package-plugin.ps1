[CmdletBinding()]
param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    & .\build.ps1 -Test -Offline:$Offline
    if ($LASTEXITCODE) {throw 'Build failed'}
    $bin = 'codex/plugins/supertoken-hooks/bin'
    New-Item -ItemType Directory -Force -Path $bin | Out-Null
    Copy-Item -LiteralPath .\st.exe -Destination $bin -Force
    Write-Output "Local marketplace: $PSScriptRoot\codex"
    $archive = Join-Path $PSScriptRoot 'target/SuperToken-hooks-windows-x64.zip'
    $tempFile = "$archive.$([guid]::NewGuid().ToString('N'))"
    # Include the .agents and .codex-plugin directories in the archive.
    [IO.Compression.ZipFile]::CreateFromDirectory((Join-Path $PSScriptRoot 'codex'), $tempFile)
    [IO.File]::Move($tempFile, $archive, $true)
    Write-Output "Marketplace archive: $archive"
} finally { Pop-Location }
