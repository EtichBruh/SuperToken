# Creates an isolated Git checkout. Never changes the parent project's Git state.
param([string]$Name = 'demo')
$ErrorActionPreference = 'Stop'
if ($Name -notmatch '^[a-zA-Z0-9_-]+$') { throw 'Choose a simple directory name.' }
$exe = Join-Path $PSScriptRoot 'st.exe'
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Run ./build.ps1 first.' }
$demo = Join-Path $PSScriptRoot "target/$Name"
if (Test-Path -LiteralPath $demo) { throw 'Demo already exists. Reuse it or pass -Name demo2.' }
if (Get-ChildItem Env: | Where-Object Name -Match '^GIT_(DIR|WORK_TREE|INDEX_FILE|COMMON_DIR|OBJECT_DIRECTORY)$') {
    throw 'Use a shell without Git directory overrides.'
}
function Invoke-DemoGit {
    git -c user.name=SuperToken -c user.email=demo@example.invalid -c commit.gpgsign=false -c core.autocrlf=false @args
    if ($LASTEXITCODE -ne 0) { throw "Git exited with $LASTEXITCODE" }
}
New-Item -ItemType Directory -Path $demo | Out-Null
Push-Location -LiteralPath $demo
try {
    Invoke-DemoGit init --quiet -b main
    @'
[paths]
player = "Player.cs"
world = "World Map.cs"

[aliases]
changes = "changed main"
showplayer = "read player"

[boilerplate]
interface = "public interface {{name}} {}\n"
'@ | Set-Content -LiteralPath .supertoken.toml -Encoding utf8
    & $exe write Player.cs record Player
    if ($LASTEXITCODE) { throw 'Could not render Player.cs' }
    Invoke-DemoGit add .supertoken.toml Player.cs
    Invoke-DemoGit commit --quiet -m 'Add player'
    Invoke-DemoGit switch --quiet -c dev
    & $exe write 'World Map.cs' record World
    if ($LASTEXITCODE) { throw 'Could not render World Map.cs' }
    Invoke-DemoGit add 'World Map.cs'
    Invoke-DemoGit commit --quiet -m 'Add world'
    Invoke-DemoGit switch --quiet -c topic
    'public sealed record Player(int Id, string Name, int Level);' | Set-Content -LiteralPath Player.cs -Encoding utf8
    Invoke-DemoGit add Player.cs
    Invoke-DemoGit commit --quiet -m 'Track player level'
    Write-Output "Ready in $demo"
    Write-Output ".\st --root target/$Name changed main player"
} finally { Pop-Location }
