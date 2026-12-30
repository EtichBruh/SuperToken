[CmdletBinding()]
param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    & .\build.ps1 -Test -Offline:$Offline
    if ($LASTEXITCODE) {throw 'Build failed'}
    & .\build.ps1 -Test -PluginOnly -Offline:$Offline
    if ($LASTEXITCODE) {throw 'MCP-free build failed'}
    $bin = 'codex/plugins/supertoken-hooks/bin'
    New-Item -ItemType Directory -Force -Path $bin | Out-Null
    Copy-Item -LiteralPath target/release/st.exe -Destination $bin -Force
    # Check the shipped launcher under the same shell as Codex Desktop.
    $previousRoot = $env:PLUGIN_ROOT
    try {
        $env:PLUGIN_ROOT = (Resolve-Path 'codex/plugins/supertoken-hooks').Path
        $hooks = (Get-Content -Raw -LiteralPath "$env:PLUGIN_ROOT/hooks/hooks.json" | ConvertFrom-Json).hooks
        foreach ($event in 'SessionStart','PreToolUse') {
            if ($hooks.$event[0].hooks[0].commandWindows -cne '& "$env:PLUGIN_ROOT\bin\st.exe" hook') {
                throw "Unexpected Windows launcher for $event"
            }
        }
        $command = $hooks.SessionStart[0].hooks[0].commandWindows
        $reply = '{"hook_event_name":"SessionStart"}' | pwsh -NoLogo -NoProfile -NonInteractive -Command $command
        if ($LASTEXITCODE -ne 0 -or ($reply | ConvertFrom-Json).hookSpecificOutput.hookEventName -ne 'SessionStart') {
            throw 'PowerShell hook launch failed'
        }
    } finally { $env:PLUGIN_ROOT = $previousRoot }
    Write-Output "Local marketplace: $PSScriptRoot\codex"
    $archive = Join-Path $PSScriptRoot 'target/SuperToken-hooks-windows-x64.zip'
    $tempFile = "$archive.$([guid]::NewGuid().ToString('N'))"
    # Include the .agents and .codex-plugin directories in the archive.
    [IO.Compression.ZipFile]::CreateFromDirectory((Join-Path $PSScriptRoot 'codex'), $tempFile)
    [IO.File]::Move($tempFile, $archive, $true)
    Write-Output "Marketplace archive: $archive"
} finally { Pop-Location }
