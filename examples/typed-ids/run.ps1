#Requires -Version 7.0
# PowerShell 7. Replay a complete patch, or check an agent's own ids.rs.
[CmdletBinding()]
param([switch]$Check, [string]$St)

$ErrorActionPreference = 'Stop'
# One deliberate compile failure below is part of the test.
$PSNativeCommandUseErrorActionPreference = $false
$root = $PSScriptRoot
$repo = (Resolve-Path "$root/../..").Path
$work = Join-Path $root "target/$([guid]::NewGuid().ToString('N'))"
$rustc = (Get-Command rustc -CommandType Application -ErrorAction SilentlyContinue).Source
if (!$rustc) { $rustc = Join-Path $HOME '.cargo/bin/rustc.exe' }
if (!(Test-Path -LiteralPath $rustc)) { throw 'Install Rust with rustup and reopen PowerShell.' }
$oldDictionary = $env:SUPERTOKEN_DICTIONARY
New-Item -ItemType Directory -Path $work -Force | Out-Null
Copy-Item -LiteralPath "$root/contract.rs" -Destination $work
$source = Join-Path $work 'ids.rs'
try {
    if ($Check) {
        Copy-Item -LiteralPath "$root/ids.rs" -Destination $source
    } else {
        if (!$St) {
            $St = Join-Path $repo 'st.exe'
            if (!(Test-Path -LiteralPath $St)) {
                & "$repo/build.ps1" -Test
                if ($LASTEXITCODE) { throw 'SuperToken build failed' }
            }
        }
        $St = (Resolve-Path -LiteralPath $St).Path
        # The fixture should give identical results with or without a global pack.
        $env:SUPERTOKEN_DICTIONARY = Join-Path $work 'empty-dictionary.toml'
        Write-Output '1. Read the contract with one request'
        & $St --root $root batch idtypes checkout
        if ($LASTEXITCODE) { throw 'Contract lookup failed' }

        Write-Output '2. Replay the Codex PreToolUse hook'
        $patch = [IO.File]::ReadAllText("$root/ids.patch")
        $patch = $patch.Replace(([string][char]13 + [char]10), [string][char]10)
        $event = @{
            hook_event_name = 'PreToolUse'
            tool_name = 'apply_patch'
            tool_input = @{ command = $patch }
            cwd = $root
        } | ConvertTo-Json -Compress
        $result = $event | & $St hook
        if ($LASTEXITCODE) { throw 'Hook failed. Check that the st executable supports hooks.' }
        $hook = ($result | ConvertFrom-Json).hookSpecificOutput
        if ($hook.permissionDecision -ne 'allow') { throw "Expansion failed: $($hook.permissionDecisionReason)" }
        $expanded = $hook.updatedInput.command
        # Decode only the expected single Add File block. Never use a patch path as a destination.
        $lines = $expanded.TrimEnd([char]10).Split([char]10)
        if ($lines.Count -lt 4 -or $lines[0] -cne '*** Begin Patch' -or
            $lines[1] -cne '*** Add File: ids.rs' -or $lines[-1] -cne '*** End Patch') {
            throw 'Unexpected patch shape'
        }
        $body = foreach ($line in $lines[2..($lines.Count-2)]) {
            if (!$line.StartsWith('+') -or $line -match '^\+\s*@st ') { throw "Unexpanded or invalid line: $line" }
            $line.Substring(1)
        }
        [IO.File]::WriteAllText($source, ($body -join [char]10) + [char]10)
        [IO.File]::WriteAllText("$work/expanded.patch", $expanded)
        $size = [Text.Encoding]::UTF8
        Write-Output ("{0} markers produced {1} Rust lines. Patch size: {2} to {3} UTF-8 bytes." -f
            ([regex]::Matches($patch,'(?m)^\+@st ')).Count, $body.Count,
            $size.GetByteCount($patch), $size.GetByteCount($expanded))
    }

    Write-Output 'Run the checkout tests'
    $test = Join-Path $work 'check.exe'
    & $rustc --edition 2021 --test "$work/contract.rs" -o $test
    if ($LASTEXITCODE) { throw 'The generated code did not compile' }
    & $test
    if ($LASTEXITCODE) { throw 'Checkout tests failed' }

    Write-Output 'Try the same code with a deliberately swapped customer and order'
    $errors = & $rustc --edition 2021 --test --cfg swapped --emit metadata --error-format=json "$work/contract.rs" -o "$work/wrong.rmeta" 2>&1
    $code = $LASTEXITCODE
    $messages = $errors -join [char]10
    if (!$code -or $messages -notmatch 'E0308' -or $messages -notmatch 'checkout\(order, customer\)') {
        throw "Expected a type mismatch at the swapped call. Got $messages"
    }
    Write-Output 'PASS: rustc rejected checkout(order, customer) with E0308.'
    Write-Output "Inspect the result in $work"
} finally {
    $env:SUPERTOKEN_DICTIONARY = $oldDictionary
}
# The expected compiler rejection above must not fail the CI step.
exit 0
