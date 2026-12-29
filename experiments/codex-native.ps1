# Offline feasibility check. No agent, provider, network or Codex configuration changes.
# The installed CLI emits its schema. Only the model's completed tool calls are synthetic.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$schemas = Join-Path $root 'target/codex-native-schema'
$server = Join-Path $root 'st.exe'
$demo = Join-Path $root 'target/demo'
if (!(Test-Path -LiteralPath $server)) { throw 'Run build.ps1 first.' }
if (!(Test-Path -LiteralPath (Join-Path $demo '.git'))) { throw 'Run demo.ps1 first.' }

codex --version
codex app-server generate-json-schema --experimental --out $schemas
if ($LASTEXITCODE) { throw 'Could not generate local Codex schema' }
$start = Get-Content -Raw (Join-Path $schemas 'v2/ThreadStartParams.json') | ConvertFrom-Json -AsHashtable
$raw = Get-Content -Raw (Join-Path $schemas 'v2/RawResponseItemCompletedNotification.json') | ConvertFrom-Json -AsHashtable
foreach ($spec in 'DynamicToolSpec', 'DynamicToolNamespaceTool') {
    $kinds = foreach ($variant in $start.definitions[$spec].oneOf) { $variant.properties.type.enum }
    Write-Output "$spec supports $($kinds -join ', ')"
}
$shapes = @{}
foreach ($shape in $raw.definitions.ResponseItem.oneOf) {
    foreach ($type in $shape.properties.type.enum) { $shapes[$type] = $shape }
}
foreach ($type in 'custom_tool_call', 'custom_tool_call_output') {
    if (!$shapes.ContainsKey($type)) { throw "Missing $type in response schema" }
    Write-Output "$type requires $($shapes[$type].required -join ', ')"
}

$startInfo = [System.Diagnostics.ProcessStartInfo]::new($server)
$startInfo.UseShellExecute = $false
$startInfo.RedirectStandardInput = $true
$startInfo.RedirectStandardOutput = $true
$startInfo.StandardInputEncoding = [System.Text.UTF8Encoding]::new($false)
$startInfo.StandardOutputEncoding = [System.Text.Encoding]::UTF8
$startInfo.CreateNoWindow = $true
foreach ($arg in '--root', $demo, 'mcp') { $startInfo.ArgumentList.Add($arg) }
$process = [System.Diagnostics.Process]::Start($startInfo)
$sequence = 0

function Send-LocalRequest([string]$Method, [hashtable]$Params, [switch]$Notify) {
    $rpc = @{ jsonrpc='2.0'; method=$Method; params=$Params }
    if (!$Notify) { $rpc.id = ++$script:sequence }
    $process.StandardInput.WriteLine(($rpc | ConvertTo-Json -Depth 10 -Compress))
    $process.StandardInput.Flush()
    if ($Notify) { return }
    $line = $process.StandardOutput.ReadLineAsync().WaitAsync([TimeSpan]::FromSeconds(10)).GetAwaiter().GetResult()
    if (!$line) { throw 'MCP server closed unexpectedly' }
    $response = $line | ConvertFrom-Json -AsHashtable
    if ($response.error -or $response.id -ne $rpc.id) { throw "Unexpected MCP response $line" }
    return $response.result
}

function Invoke-SimulatedCall([hashtable]$Call) {
    if ($Call.type -cne 'custom_tool_call' -or $Call.name -cne 'st' -or !$Call.call_id -or
        $Call.input -isnot [string] -or $Call.input -match '[\r\n\x00]' -or !$Call.input.Trim() -or
        [Text.Encoding]::UTF8.GetByteCount($Call.input) -gt 8192) { throw 'Invalid simulated call' }
    # Keep JSON construction entirely on the host side.
    $result = Send-LocalRequest 'tools/call' @{ name='st'; arguments=@{ line=$Call.input } }
    $body = $result.content[0].text
    if ($result.isError) { $body = "ERROR $body" }
    return @{ type='custom_tool_call_output'; call_id=$Call.call_id; output=$body }
}

try {
    $null = Send-LocalRequest 'initialize' @{
        protocolVersion='2025-11-25'
        capabilities=@{}
        clientInfo=@{name='offline-replay';version='1'}
    }
    Send-LocalRequest 'notifications/initialized' @{} -Notify
    $listed = Send-LocalRequest 'tools/list' @{}
    $tool = $listed.tools | Where-Object name -EQ 'st'
    if ($tool.inputSchema.properties.line.type -ne 'string') { throw 'Expected st(line)' }
    $cases = [ordered]@{
        'changed main player' = 'Player.cs'
        'read player 1 1' = 'public sealed record Player(int Id, string Name, int Level);'
        'capture saved read player 1 1' = 'saved text saved in session'
        'expand Value = @saved' = 'Value = public sealed record Player(int Id, string Name, int Level);'
        'expand "A  B" \path' = '"A  B" \path'
        'interface IPlayer' = 'public interface IPlayer {}'
        'leave paths' = 'leave paths'
        'changed dev world' = 'ERROR inactive group paths'
    }
    foreach ($entry in $cases.GetEnumerator()) {
        $call = @{ type='custom_tool_call'; name='st'; input=$entry.Key; call_id="example_$sequence" }
        $reply = Invoke-SimulatedCall $call
        foreach ($item in $call, $reply) {
            foreach ($key in $shapes[$item.type].required) {
                if (!$item.ContainsKey($key)) { throw "Missing $key" }
            }
        }
        if ($reply.call_id -cne $call.call_id -or $reply.output.Trim() -cne $entry.Value) {
            throw "Unexpected result for $($entry.Key) — $($reply.output)"
        }
        Write-Output "PASS $($entry.Key) -> $($reply.output.Trim())"
    }
} finally {
    $process.StandardInput.Close()
    if (!$process.WaitForExit(3000)) { $process.Kill() }
    $process.Dispose()
}
