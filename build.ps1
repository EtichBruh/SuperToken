#Requires -Version 7.0
param([switch]$Test, [switch]$Offline, [switch]$PluginOnly)
$ErrorActionPreference = 'Stop'
$previousHome = $env:CARGO_HOME
$previousPath = $env:PATH
Push-Location -LiteralPath $PSScriptRoot
try {
    if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
        $env:PATH = (Join-Path $HOME '.cargo/bin') + [IO.Path]::PathSeparator + $env:PATH
    }
    if (!(Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Install Rust and Cargo first.' }
    if (!$env:CARGO_HOME -and (Test-Path -LiteralPath target/cargo-home/registry)) {
        $env:CARGO_HOME = Join-Path $PSScriptRoot 'target/cargo-home'
    }
    $flags = @('--release','--locked')
    if ($PluginOnly) { $flags += '--no-default-features' }
    if ($Offline) { $flags += '--offline' }
    New-Item -ItemType Directory -Force -Path target/logs | Out-Null
    $steps = @('build')
    if ($Test) { $steps += 'test' }
    foreach ($step in $steps) {
        $log = "target/logs/$step-$(Get-Date -Format yyyyMMdd-HHmmssfff).log"
        & cargo $step @flags *> $log
        $code = $LASTEXITCODE
        if ($code -ne 0) {
            Get-Content -LiteralPath $log -Tail 35
            Write-Output "Full output in $log"
            exit $code
        }
        if ($step -eq 'test') {
            Select-String -LiteralPath $log -Pattern 'test result: ok\. [1-9]' | ForEach-Object Line
        }
    }
    if (!$PluginOnly) {
        Copy-Item -LiteralPath target/release/st.exe -Destination ./st.exe -Force
        Write-Output 'Ready: .\st list'
    }
} finally {
    $env:PATH = $previousPath
    $env:CARGO_HOME = $previousHome
    Pop-Location
}
