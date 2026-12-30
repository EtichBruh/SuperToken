[CmdletBinding()]
param([switch]$Offline)
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    & .\build.ps1 -Test -Offline:$Offline
    if ($LASTEXITCODE) {throw 'Build failed'}
    & .\build.ps1 -Test -PluginOnly -Offline:$Offline
    if ($LASTEXITCODE) {throw 'MCP-free build failed'}
    foreach ($hostName in 'codex','claude') {
        $bin = "$hostName/plugins/supertoken-hooks/bin"
        New-Item -ItemType Directory -Force -Path $bin | Out-Null
        Copy-Item -LiteralPath target/release/st.exe -Destination $bin -Force
    }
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
    # Claude Code starts the executable directly, without a shell.
    $reply = '{"hook_event_name":"SessionStart"}' | & ./claude/plugins/supertoken-hooks/bin/st.exe hook claude
    if ($LASTEXITCODE -ne 0 -or ($reply | ConvertFrom-Json).hookSpecificOutput.hookEventName -ne 'SessionStart') {
        throw 'Claude Code hook launch failed'
    }
    $archives = [ordered]@{
        codex = 'SuperToken-hooks-windows-x64.zip'
        claude = 'SuperToken-claude-hooks-windows-x64.zip'
    }
    foreach ($hostName in $archives.Keys) {
        Write-Output "Local marketplace: $PSScriptRoot\$hostName"
        $archive = Join-Path $PSScriptRoot "target/$($archives[$hostName])"
        $tempFile = "$archive.$([guid]::NewGuid().ToString('N'))"
        # Include the dot-prefixed manifest directories in the archive.
        [IO.Compression.ZipFile]::CreateFromDirectory((Join-Path $PSScriptRoot $hostName), $tempFile)
        [IO.File]::Move($tempFile, $archive, $true)
        Write-Output "Marketplace archive: $archive"
    }
} finally { Pop-Location }
