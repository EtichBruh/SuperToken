#Requires -Version 7.0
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
        $skill = "$hostName/plugins/supertoken-hooks/skills/supertoken-hooks"
        New-Item -ItemType Directory -Force -Path $skill | Out-Null
        Copy-Item -LiteralPath skills/supertoken-hooks/SKILL.md -Destination $skill -Force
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
    # Include the licenses from the locked dependency graph in every archive.
    $cargo = (Get-Command cargo -CommandType Application -ErrorAction SilentlyContinue).Source
    if (!$cargo) { $cargo = Join-Path $HOME '.cargo/bin/cargo.exe' }
    $previousHome = $env:CARGO_HOME
    try {
        if (!$env:CARGO_HOME -and (Test-Path -LiteralPath target/cargo-home/registry)) {
            $env:CARGO_HOME = Join-Path $PSScriptRoot 'target/cargo-home'
        }
        $graph = & $cargo metadata --offline --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json -Depth 100
        if ($LASTEXITCODE) {throw 'Could not load license inventory'}
    } finally { $env:CARGO_HOME = $previousHome }
    $notices = foreach ($crate in $graph.packages | Where-Object source | Sort-Object name,version) {
        "---- $($crate.name) $($crate.version) ($($crate.license)) ----"
        $licenses = Get-ChildItem -LiteralPath (Split-Path $crate.manifest_path) -File |
            Where-Object Name -Match '^(LICEN[SC]E|COPYING|NOTICE)' | Sort-Object Name
        if (!$licenses) {throw "Review license for $($crate.name)"}
        foreach ($license in $licenses) { Get-Content -Raw -LiteralPath $license.FullName }
    }
    $notices | Set-Content -Encoding utf8 -LiteralPath target/THIRD-PARTY-NOTICES.txt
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
        $zip = [IO.Compression.ZipFile]::Open($tempFile, 'Update')
        try {
            foreach ($file in 'LICENSE','README.md','CODEX-PLUGIN.md','CLAUDE-PLUGIN.md','target/THIRD-PARTY-NOTICES.txt') {
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Resolve-Path $file).Path, (Split-Path $file -Leaf))
            }
        } finally { $zip.Dispose() }
        [IO.File]::Move($tempFile, $archive, $true)
        Write-Output "Marketplace archive: $archive"
    }
} finally { Pop-Location }
