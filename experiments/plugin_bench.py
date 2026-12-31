"""Replay the installed Windows hooks, compare actual MCP results and count example inputs.
Run from the plugin branch with python -B experiments/plugin_bench.py PLUGIN_ROOT.
Does not start a model turn, modify hook trust or execute arbitrary user-supplied commands.
"""
import json
import os
from pathlib import Path
import statistics
import subprocess as sp
import sys
import tempfile
import time

import tiktoken

def pack(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False)

def costs(enc, line):
    count = lambda x: len(enc.encode_ordinary(x))
    shell = "@st " + line
    return [
        count(pack({"line": line})),
        count(pack({"cmd": shell})),
        count("text((await tools.mcp__supertoken__st({line:" + pack(line) + "})).content[0].text)"),
        count("text((await tools.exec_command({cmd:" + pack(shell) + "})).output)"),
    ]

def main(root, plugin):
    exe = Path("st.exe").resolve()  # Standard CLI with optional MCP enabled
    native = plugin / "bin/st.exe"  # Built --no-default-features
    hooks = json.loads((plugin / "hooks/hooks.json").read_text())["hooks"]
    env = dict(os.environ, SUPERTOKEN_SESSION_DIR=str(root / ".git"), PLUGIN_ROOT=str(plugin), PLUGIN_DATA=str(root / "state"),
               SUPERTOKEN_DICTIONARY=str(root / "no_global.toml"))
    cfg = root / ".supertoken.toml"
    cfg.write_text('[paths]\nengine="src/sample.rs"\n[aliases]\nsrcdiff="work ./src"\n'
                   'testdiff="work ./tests"\nvocabdiff="work .supertoken.toml"\n'
                   '[boilerplate]\nitem="class {{name}} {}\\n"\n', encoding="utf-8")
    files = [root / d / "sample.rs" for d in ["src", "tests"]]
    for f in files:
        f.parent.mkdir()
        f.write_bytes(b"// example\n")
    for args in [["init","-q"],["config","--local","core.autocrlf","false"],["add","--","."]]:
        sp.run(["git",*args], cwd=root, env=env, check=True)
    for f in [cfg,*files]:
        with f.open("ab") as out:
            out.write(b"# updated\n" if f == cfg else b"// updated\n")

    def hook(event, tool="", command=""):
        payload = dict(hook_event_name=event, cwd=str(root), session_id="bench",
                       tool_name=tool, tool_input={"command":command})
        cmd = hooks[event][0]["hooks"][0]["commandWindows"]
        # Match the PowerShell launcher used by Codex Desktop on Windows.
        if cmd != r'& "$env:PLUGIN_ROOT\bin\st.exe" hook':
            raise ValueError(f"Unexpected {event} launch command: {cmd!r}")
        output = sp.check_output(["pwsh","-NoLogo","-NoProfile","-NonInteractive","-Command",cmd],
                                 cwd=root, env=env, input=pack(payload).encode())
        return json.loads(output).get("hookSpecificOutput",{})

    def rewrite(tool, command):
        result = hook("PreToolUse", tool, command)
        assert result["permissionDecision"] == "allow", result
        return result["updatedInput"]["command"]

    def pwsh(command):
        return sp.check_output(["pwsh","-NoProfile","-NonInteractive","-Command",command],
                               cwd=root,env=env).decode()

    hint = hook("SessionStart")["additionalContext"]
    assert "@st bind" in hint, hint
    assert not hook("PreToolUse", "Bash", "git status")
    assert not hook("PreToolUse","apply_patch","*** Begin Patch\n*** Add File: a\n+@decorator\n*** End Patch")
    assert not hook("PreToolUse", "Bash", "st --version")
    assert hook("PreToolUse", "Bash", "@st status; echo invalid")["permissionDecision"]=="deny"
    invalid = rewrite("Bash","@st raw ../file")
    assert sp.run(["pwsh","-NoProfile","-NonInteractive","-Command",invalid],
                  cwd=root,env=env,capture_output=True).returncode != 0
    assert hook("PreToolUse","apply_patch","*** Begin Patch\n*** Add File: a\n+@st missing\n*** End Patch")["permissionDecision"]=="deny"
    replies=[hook("PreToolUse","Bash","git diff --cached --stat") for _ in range(4)]
    assert [bool(x) for x in replies]==[False,False,True,False]
    print("Git hint:",replies[2]["additionalContext"])
    # Probe the actual suggestions, including their activation prefix.
    shortcuts = {}
    native_only = ["git status", "git status -sb", "git status --short --branch", "git diff --cached"]
    for i, command in enumerate(native_only + [
            "git rev-parse --show-toplevel", "git diff --cached --stat", "git diff --cached --check",
            "git log --oneline -5", "git log --oneline -n 5", "git diff --stat main...HEAD"]):
        payload = dict(hook_event_name="PreToolUse", tool_name="Bash", session_id=f"check-{i}",
                       cwd=str(root), tool_input={"command": command})
        for turn in range(3):
            result = json.loads(sp.check_output([native, "hook"], cwd=root, env=env,
                                                input=pack(payload).encode()))
            if turn < 2 or command in native_only:
                assert not result, command
        if result:
            message = result["hookSpecificOutput"]["additionalContext"]
            shortcuts[command] = message.removeprefix("Shortcut: ")
    assert len(shortcuts) == 6
    queries=["status","raw engine","read engine 1 4","batch srcdiff testdiff vocabdiff"]
    templates=["record Player","struct Inventory","rstest check_state","item Enemy"]
    patches=[]
    with sp.Popen([exe,"mcp"], cwd=root,env=env,stdin=sp.PIPE,stdout=sp.PIPE) as server:
        seq=0
        def send(method, params, notify=False):
            nonlocal seq
            msg=dict(jsonrpc="2.0",method=method,params=params)
            if not notify:
                seq+=1
                msg["id"]=seq
            server.stdin.write((pack(msg)+"\n").encode())
            server.stdin.flush()
            if not notify:
                reply=json.loads(server.stdout.readline())
                assert reply["id"]==seq
                return reply["result"]
        def mcp(line):
            data=send("tools/call",dict(name="st",arguments=dict(line=line)))
            assert not data.get("isError"),data
            return data["content"][0]["text"]
        send("initialize",dict(protocolVersion="2025-11-25",capabilities={},clientInfo=dict(name="bench",version="1")))
        send("notifications/initialized",{},True)
        for q in queries:
            expanded=rewrite("Bash","@st "+q)
            result, expected = pwsh(expanded), mcp(q)
            assert result == expected, (q, result[:250], expected[:250])
            print("same result:",q)
        for q in templates:
            head="*** Begin Patch\n*** Add File: Example.txt\n"
            end="*** End Patch"
            compact=head+"+@st "+q+"\n"+end
            literal=head+"".join("+"+s+"\n" for s in mcp(q).splitlines())+end
            assert rewrite("apply_patch",compact)==literal
            patches.append((q,compact,literal))
        def median(fn,n):
            fn()
            samples=[]
            for _ in range(n):
                start=time.perf_counter_ns()
                fn()
                samples.append((time.perf_counter_ns()-start)/1e6)
            return round(statistics.median(samples),2)
        print("local ms (median):",dict(mcp_raw=median(lambda:mcp("raw engine"),20),
            pre=median(lambda:rewrite("Bash","@st raw engine"),15),
            passthrough=median(lambda:hook("PreToolUse","Bash","git status"),10),
            direct_hook=median(lambda:sp.check_output([native,"hook"],cwd=root,env=env,
                input=pack(dict(hook_event_name="PreToolUse",cwd=str(root),session_id="bench",
                    tool_name="Bash",tool_input={"command":"@st raw engine"})).encode()),15),
            direct_read=median(lambda:sp.check_output([native,"plugin","bench","read engine 1 4"],cwd=root,env=env),15),
            shell_with_hook=median(lambda:pwsh(rewrite("Bash","@st raw engine")),7)))
        server.stdin.close()

    for name in ["o200k_base","cl100k_base"]:
        enc=tiktoken.get_encoding(name)
        count=lambda s:len(enc.encode_ordinary(s))
        for literal, shortcut in shortcuts.items():
            assert shortcut.startswith("@st ") and count(literal) - count(shortcut) >= 2, literal
        print(name, "status kept native", count("git status"), "tokens. Verified", len(shortcuts), "Git hints.")
        print(name,"session start",count(hint),"direct MCP/shell, JS MCP/shell")
        for q in queries:
            print(q,costs(enc,q))
        print("patch: marker / literal / MCP argument + literal / JS MCP + literal")
        for q,short,long in patches:
            args=costs(enc,q)
            print(q,[count(short),count(long),args[0]+count(long),args[2]+count(long)])

if __name__=="__main__":
    with tempfile.TemporaryDirectory() as repo:
        main(Path(repo),Path(sys.argv[1]).resolve())
