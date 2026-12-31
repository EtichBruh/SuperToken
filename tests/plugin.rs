use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use tempfile::tempdir;

fn send(root: &Path, event: &str, tool: &str, command: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_st"))
        .arg("hook")
        .env("SUPERTOKEN_DICTIONARY", "")
        .env("SUPERTOKEN_SESSION_DIR", root)
        .env("PLUGIN_DATA", root.join("data"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = json!({"hook_event_name":event,"session_id":"fixture","cwd":root,"tool_name":tool,
        "tool_input":{"command":command},"tool_response":"never store this"});
    write!(child.stdin.take().unwrap(), "{request}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

fn codex_shells() -> &'static [&'static str] {
    if cfg!(windows) {
        &["pwsh", "powershell"]
    } else {
        &["bash"]
    }
}

fn shell(program: &str, command: &str) -> Command {
    let mut cmd = Command::new(program);
    if program == "bash" {
        cmd.arg("-c");
    } else {
        cmd.args(["-NoProfile", "-NonInteractive", "-Command"]);
    }
    cmd.arg(command);
    cmd
}

#[test]
fn shell_expands_through_bundled_cli_and_keeps_data_literal() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    std::fs::write(root.join(".supertoken.toml"),
        "[paths]\nexample='example file.txt'\n[aliases]\nsource='raw example'\n[text]\ncmd='Write-Output SHOULD_NOT_RUN'").unwrap();
    std::fs::write(root.join("example file.txt"), "literal $test\n").unwrap();
    for (query, expected) in [
        ("@st source", "literal $test"),
        ("@st raw example", "literal $test"),
        ("@st cmd", "Write-Output SHOULD_NOT_RUN"),
        ("@st inter echo  cmd", "echo  Write-Output SHOULD_NOT_RUN"),
        ("@st inter example\n @example", "example file.txt\n example"),
        ("@st batch source cmd", "[2 cmd]"),
    ] {
        let reply = send(root, "PreToolUse", "Bash", query);
        let hook = &reply["hookSpecificOutput"];
        assert_eq!(hook["permissionDecision"], "allow");
        let command = hook["updatedInput"]["command"].as_str().unwrap();
        assert!(!command.contains("SHOULD_NOT_RUN"));
        assert_eq!(send(root, "PreToolUse", "Bash", command), json!({}));
        let result = shell(codex_shells()[0], command)
            .current_dir(root)
            .env("SUPERTOKEN_DICTIONARY", "")
            .env("SUPERTOKEN_SESSION_DIR", root)
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result.stderr);
        assert!(String::from_utf8(result.stdout).unwrap().contains(expected));
    }
}

#[test]
fn unrelated_calls_pass_and_unsafe_requests_fail() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    for cmd in [
        "git status",
        "st status",
        "st --version",
        "@status",
        "git @st status",
        "Write-Output '@st raw file'",
        "echo st status",
        ".\\st raw engine",
        "status",
        "git diff; echo st",
    ] {
        assert_eq!(send(root, "PreToolUse", "Bash", cmd), json!({}));
    }
    assert_eq!(
        send(root, "PreToolUse", "mcp__test__tool", "@st status"),
        json!({})
    );
    for cmd in [
        "@st status; echo bad",
        "@st write result.txt struct Cat",
        "@st plugin test status",
        "@st --root elsewhere status",
        "@st hook",
        "@st status\nst log",
        #[cfg(windows)]
        "@st session text bad x\u{2019};echo danger",
    ] {
        let reply = send(root, "PreToolUse", "Bash", cmd);
        assert_eq!(
            reply["hookSpecificOutput"]["permissionDecision"], "deny",
            "{cmd}"
        );
    }
    assert!(!root.join(".supertoken.toml").exists());
    assert!(!root.join("result.txt").exists());
}

#[test]
fn patch_snippets_preserve_structure_and_indentation() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    std::fs::write(
        root.join(".supertoken.toml"),
        "[text]\nexample=\"one\\n*** Delete File: other.txt\\n-removed\\n@st example\\n\"",
    )
    .unwrap();
    let patch = "*** Begin Patch\n*** Update File: file.cs\n@@\n-@st record Old\n+  @st record New\n+@st example\n+@decorator\n*** End Patch";
    let reply = send(root, "PreToolUse", "apply_patch", patch);
    let output = &reply["hookSpecificOutput"]["updatedInput"]["command"];
    assert_eq!(
        output,
        "*** Begin Patch\n*** Update File: file.cs\n@@\n-@st record Old\n+  public sealed record New(int Id, string Name);\n+one\n+*** Delete File: other.txt\n+-removed\n+@st example\n+@decorator\n*** End Patch"
    );
    let implicit = "*** Begin Patch\n*** Add File: a\n+  @st inter say  example\n*** End Patch";
    let out = send(root, "PreToolUse", "apply_patch", implicit);
    assert_eq!(
        out["hookSpecificOutput"]["updatedInput"]["command"],
        "*** Begin Patch\n*** Add File: a\n+  say  one\n+  *** Delete File: other.txt\n+  -removed\n+  @st example\n*** End Patch"
    );
    let plain = "*** Begin Patch\n*** Add File: a\n+@record Foo\n*** End Patch";
    let escaped = "*** Begin Patch\r\n*** Add File: a\r\n+  @@st record Old\r\n*** End Patch";
    assert_eq!(
        send(root, "PreToolUse", "apply_patch", escaped)["hookSpecificOutput"]["updatedInput"]["command"],
        escaped.replace("@@st", "@st")
    );
    assert_eq!(send(root, "PreToolUse", "apply_patch", plain), json!({}));
    for bad in ["status", "missing", "raw Cargo.toml", "struct Invalid-Name"] {
        assert_eq!(
            send(
                root,
                "PreToolUse",
                "apply_patch",
                &patch.replace("record New", bad)
            )["hookSpecificOutput"]["permissionDecision"],
            "deny"
        );
    }
}

#[test]
fn session_guidance_and_fixed_category_suggestions() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    assert!(
        send(root, "SessionStart", "", "")["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("@st")
    );
    assert_eq!(send(root, "PreToolUse", "Bash", "echo private"), json!({}));
    for command in [
        "git status",
        "git status -sb",
        "git status --short --branch",
        "git diff --cached",
    ] {
        for _ in 0..4 {
            assert_eq!(send(root, "PreToolUse", "Bash", command), json!({}));
        }
    }
    assert!(!root.join("data").exists());
    for i in 1..=5 {
        let reply = send(root, "PreToolUse", "Bash", "git diff --cached --stat");
        assert_eq!(
            reply["hookSpecificOutput"]["additionalContext"].is_string(),
            i == 3
        );
    }
    assert!(!root.join("data/counts").exists());
}

fn plugin(root: &Path, id: &str, line: &str) -> std::result::Result<String, String> {
    let out = Command::new(env!("CARGO_BIN_EXE_st"))
        .current_dir(root)
        .env("SUPERTOKEN_DICTIONARY", root.join("global.toml"))
        .env("SUPERTOKEN_SESSION_DIR", root.parent().unwrap())
        .args(["plugin", id, line])
        .output()
        .unwrap();
    if out.status.success() {
        Ok(String::from_utf8(out.stdout).unwrap())
    } else {
        Err(String::from_utf8(out.stderr).unwrap())
    }
}

#[test]
fn session_survives_processes_without_crossing_workspaces() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("one");
    let other = dir.path().join("two");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&other).unwrap();
    std::fs::write(root.join("file.txt"), "alpha\nbeta\n").unwrap();
    let ask = |line: &str| plugin(&root, "fixture", line).unwrap();
    ask("session text inner @outer");
    ask("session text outer @inner");
    assert_eq!(ask("expand @outer @@st"), "@inner @st");
    assert!(plugin(&root, "other", "inner").is_err());
    assert!(plugin(&other, "fixture", "inner").is_err());
    assert_eq!(ask("bind localread raw file.txt"), "alpha\nbeta\n");
    ask("capture memo localread");
    assert_eq!(ask("display memo"), "alpha\nbeta\n");
    assert_eq!(
        ask("batch\nraw file.txt\nexpand @memo"),
        "[1 raw]\nalpha\nbeta\n[2 expand] = [1]\n"
    );
    assert!(ask("stats").contains("saved"));
    ask("leave text");
    assert!(plugin(&root, "fixture", "inner").is_err());
    ask("use text");
    ask("suggest 2");
    ask("read file.txt 1 1");
    assert!(!ask("read file.txt 2 1").contains("accept"));
    let hint = ask("suggest");
    let id = hint
        .split_once("accept ")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap();
    ask(&format!("accept {id} rows"));
    assert_eq!(ask("rows 1 1").trim(), "alpha");
    ask("project text shared example");
    ask("global text globalword hi");
    ask("session clear");
    assert!(plugin(&root, "fixture", "memo").is_err());
    assert_eq!(ask("shared"), "example");
    assert_eq!(ask("globalword"), "hi");
    for bad in [
        "hook",
        "plugin sid raw file.txt",
        "write a.txt memo",
        "mcp",
        "--root .. status",
        "raw ../file",
        "batch status global",
        "batch\nproject text x bad",
        "session aliases loop loop",
    ] {
        assert!(plugin(&root, "fixture", bad).is_err(), "{bad}");
    }
}

#[test]
fn session_templates_and_shell_escapes_are_literal() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    let failed = Command::new(env!("CARGO_BIN_EXE_st"))
        .current_dir(root)
        .env("SUPERTOKEN_DICTIONARY", "")
        .env("SUPERTOKEN_SESSION_DIR", root)
        .args(["plugin", "fixture", "raw ../outside"])
        .output()
        .unwrap();
    assert!(!failed.status.success());
    let probe = "*** Begin Patch\n*** Add File: a\n+@st struct Test\n*** End Patch";
    assert_eq!(
        send(root, "PreToolUse", "apply_patch", probe)["hookSpecificOutput"]["permissionDecision"],
        "allow"
    );
    for (line, expected) in [
        ("@@st status", "@st status"),
        (
            "@st session text greeting it's $(throw 2); @st status",
            "saved text",
        ),
        ("@st greeting", "it's $(throw 2); @st status"),
        ("@st batch\ngreeting\nexpand @greeting", "[2 expand] = [1]"),
    ] {
        let hook = send(root, "PreToolUse", "Bash", line);
        let cmd = hook["hookSpecificOutput"]["updatedInput"]["command"]
            .as_str()
            .unwrap();
        let out = shell(codex_shells()[0], cmd)
            .current_dir(root)
            .env("SUPERTOKEN_SESSION_DIR", root)
            .env("SUPERTOKEN_DICTIONARY", "")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{line}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(String::from_utf8_lossy(&out.stdout).contains(expected));
    }
    let patch = "*** Begin Patch\n*** Add File: a\n+@st greeting\n*** End Patch";
    assert_eq!(
        send(root, "PreToolUse", "apply_patch", patch)["hookSpecificOutput"]["updatedInput"]["command"],
        patch.replace("@st greeting", "it's $(throw 2); @st status")
    );
}

#[test]
fn parallel_session_writers_preserve_words_and_expire_inactive_sessions() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    std::thread::scope(|scope| {
        for i in 0..5 {
            let root = &root;
            scope.spawn(move || {
                plugin(root, "parallel", &format!("session text word{i} value{i}")).unwrap()
            });
        }
    });
    for i in 0..5 {
        assert_eq!(
            plugin(&root, "parallel", &format!("word{i}")).unwrap(),
            format!("value{i}")
        );
    }
    let db = rusqlite::Connection::open(dir.path().join("supertoken-sessions-v1.sqlite3")).unwrap();
    db.execute("UPDATE sessions SET updated=0", []).unwrap();
    assert!(plugin(&root, "parallel", "word1").is_err());
    plugin(&root, "fresh", "stats").unwrap();
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sessions WHERE id='parallel'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn quotes_survive_host_shells_and_patch_counts_are_separate() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join(".supertoken.toml"),
        "[text]\nmyString='Hello {other}'\nother='bad'",
    )
    .unwrap();
    let hook = send(
        root,
        "PreToolUse",
        "Bash",
        r#"@st $"echo {myString} ""hi"" {{x}}""#,
    );
    for program in codex_shells() {
        let command = hook["hookSpecificOutput"]["updatedInput"]["command"]
            .as_str()
            .unwrap();
        let result = shell(program, command)
            .current_dir(root)
            .env("SUPERTOKEN_SESSION_DIR", root)
            .env("SUPERTOKEN_DICTIONARY", "")
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(result.stdout).unwrap(),
            r#"echo Hello {other} ""hi"" {x}"#
        );
    }
    let ask = |line: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_st"))
            .current_dir(root)
            .env("SUPERTOKEN_SESSION_DIR", root)
            .env("SUPERTOKEN_DICTIONARY", "")
            .args(["plugin", "fixture", line])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    ask("stats reset");
    std::fs::write(root.join("big.txt"), "A".repeat(60000)).unwrap();
    ask("capture big raw big.txt");
    assert_eq!(ask("display big").len(), 60000);
    let before = ask("stats");
    assert!(
        before.contains("~0 input tokens saved") && before.contains("0 markers"),
        "{before}"
    );
    let patch = "*** Begin Patch\n*** Add File: a\n+@@st big\n+@st fmt prefix {big}\n*** End Patch";
    let output = send(root, "PreToolUse", "apply_patch", patch);
    assert!(
        output["hookSpecificOutput"]["updatedInput"]["command"]
            .as_str()
            .unwrap()
            .contains("+@st big\n+prefix AAA")
    );
    let stats = ask("stats");
    assert!(
        stats.contains("1 markers") && stats.contains("~1499"),
        "{stats}"
    );
    ask("stats reset");
    assert!(ask("stats").contains("0 markers"));
    let small = "*** Begin Patch\n*** Add File: a\n+@st inter ok\n*** End Patch";
    send(root, "PreToolUse", "apply_patch", small);
    assert!(ask("stats").contains("extra generation tokens"));
}

#[test]
fn missing_store_allows_reads_but_rejects_mutations() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join("a.txt"), "ok").unwrap();
    for (line, success) in [
        ("raw a.txt", true),
        ("help", true),
        ("session text x y", false),
        ("project text x y", false),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_st"))
            .current_dir(root)
            .env("SUPERTOKEN_SESSION_DIR", root.join("missing"))
            .env("SUPERTOKEN_DICTIONARY", "")
            .args(["plugin", "fixture", line])
            .output()
            .unwrap();
        assert_eq!(out.status.success(), success, "{line}");
    }
    assert!(!root.join(".supertoken.toml").exists());
}

#[test]
fn concurrent_definitions_have_one_winner_per_scope() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    for scope in ["session", "project", "global"] {
        let results = std::thread::scope(|s| {
            let workers: Vec<_> = (0..4)
                .map(|i| {
                    let r = &root;
                    s.spawn(move || {
                        plugin(
                            r,
                            if scope == "session" {
                                "shared"
                            } else {
                                ["a", "b", "c", "d"][i]
                            },
                            &format!("{scope} text {scope}{i} same"),
                        )
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|w| w.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(
            results.iter().filter(|r| r.is_ok()).count(),
            1,
            "{results:?}"
        );
        assert!(
            results
                .iter()
                .filter_map(|r| r.as_ref().err())
                .all(|e| e.contains("reuse")),
            "{results:?}"
        );
    }
}

#[test]
fn command_estimate_rounds_the_batch_once() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("a"), "ok").unwrap();
    let ask = |line: &str| plugin(&root, "counts", line).unwrap();
    let estimate = ask("stats inspect files");
    assert!(estimate.contains("extra input tokens"), "{estimate}");
    ask("batch\nraw ./a\nraw ./a\nraw ./a");
    let stats = ask("stats");
    // @st batch + three newline-delimited raw requests = 33 bytes.
    assert!(
        stats.contains("commands ~9 typed") && stats.contains("2 calls combined"),
        "{stats}"
    );
    ask("raw ./a");
    let stats = ask("stats");
    assert!(stats.contains("commands ~12 typed"), "{stats}");
}

#[test]
fn blocked_dictionary_writer_does_not_hold_sqlite() {
    let dir = tempdir().unwrap();
    let root = dir.path().join("repo");
    let locks = dir.path().join("locks");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&locks).unwrap();
    let cmd = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_st"));
        c.current_dir(&root)
            .env("SUPERTOKEN_DICTIONARY", "")
            .env("SUPERTOKEN_SESSION_DIR", dir.path())
            .env("TEMP", &locks)
            .env("TMP", &locks)
            .env("TMPDIR", &locks);
        c
    };
    let init = cmd()
        .args(["project", "text", "first", "one"])
        .output()
        .unwrap();
    assert!(init.status.success(), "{init:?}");
    let lock = std::fs::read_dir(&locks)
        .unwrap()
        .filter_map(|f| f.ok().map(|e| e.path()))
        .find(|f| f.extension().is_some_and(|ext| ext == "lock"))
        .unwrap();
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock)
        .unwrap();
    file.lock().unwrap();
    let mut waiting = cmd()
        .args(["plugin", "writer", "project text second two"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Wait for the writer to open its session before exercising a second one.
    let db = dir.path().join("supertoken-sessions-v1.sqlite3");
    for _ in 0..300 {
        if db.metadata().is_ok_and(|m| m.len() > 0) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let other = plugin(&root, "other", "session text city Boston");
    let blocked = waiting.try_wait().unwrap().is_none();
    drop(file);
    let result = waiting.wait_with_output().unwrap();
    assert!(blocked && result.status.success(), "{result:?}");
    other.unwrap();
    assert_eq!(
        plugin(&root, "other", "fmt hello {city}").unwrap(),
        "hello Boston"
    );
}

#[test]
fn inline_edits_and_host_commands_use_different_sources() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join(".supertoken.toml"),
        "[text]\npart='project'\nagain='@st{part}'\n",
    )
    .unwrap();
    let hook = |tool, cmd| send(root, "PreToolUse", tool, cmd)["hookSpecificOutput"].clone();
    let patch = "*** Begin Patch\n*** Update File: script.py\n@@\n-print('@st{part}')\n+print('@st{part}', '@st{again}', '@@st{part}')\n*** End Patch";
    let out = hook("apply_patch", patch);
    assert_eq!(
        out["updatedInput"]["command"],
        "*** Begin Patch\n*** Update File: script.py\n@@\n-print('@st{part}')\n+print('project', '@st{part}', '@st{part}')\n*** End Patch"
    );
    let define = |request| {
        let out = Command::new(env!("CARGO_BIN_EXE_st"))
            .current_dir(root)
            .env("SUPERTOKEN_DICTIONARY", "")
            .env("SUPERTOKEN_SESSION_DIR", root)
            .args(["plugin", "fixture", request])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    define("session text greeting hello");
    define("capture untrusted part");
    define("session text nested @st status");
    for request in [
        "@st run {part}",
        "@st run {untrusted}",
        "@st run {missing}",
        "@st run {status}",
        "@st run {nested}",
        "@st run echo data",
    ] {
        assert_eq!(
            hook("Bash", request)["permissionDecision"],
            "deny",
            "{request}"
        );
    }
    let script = "@st run @'\nprint('{{literal}} {greeting}')\n'@ | python -";
    let output = hook("Bash", script);
    assert_eq!(
        output["updatedInput"]["command"],
        "@'\nprint('{literal} hello')\n'@ | python -"
    );
    assert_eq!(hook("Bash", "echo '@st{greeting}'"), Value::Null);
    let launcher = hook("Bash", "@st run {codexpy} report.py");
    if cfg!(windows) {
        assert!(
            launcher["updatedInput"]["command"]
                .as_str()
                .unwrap()
                .ends_with("/python.exe report.py")
        );
    } else {
        assert_eq!(launcher["permissionDecision"], "deny");
    }
    let cmd = hook("Bash", "@st run echo '{greeting}'");
    let res = shell(
        codex_shells()[0],
        cmd["updatedInput"]["command"].as_str().unwrap(),
    )
    .current_dir(root)
    .output()
    .unwrap();
    assert!(res.status.success());
    assert_eq!(String::from_utf8_lossy(&res.stdout).trim(), "hello");
    define("session clear");
    assert_eq!(
        hook("Bash", "@st run echo {greeting}")["permissionDecision"],
        "deny"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn linux_manifest_runs_bash_with_private_shared_session_storage() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let temp = tempdir().unwrap();
    let root = temp.path();
    let plugin = root.join("plugin's directory");
    std::fs::create_dir_all(plugin.join("bin")).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_st"), plugin.join("bin/st")).unwrap();
    let hooks: Value = serde_json::from_str(include_str!(
        "../codex/plugins/supertoken-hooks/hooks/hooks.json"
    ))
    .unwrap();
    let bash = |cmd: &str| {
        let mut c = Command::new("bash");
        c.arg("-c")
            .arg(cmd)
            .current_dir(root)
            .env("TMPDIR", root)
            .env_remove("SUPERTOKEN_SESSION_DIR")
            .env("SUPERTOKEN_DICTIONARY", "")
            .env("PLUGIN_ROOT", &plugin);
        c
    };
    let event = |name: &str, tool: &str, cmd: &str| {
        let launcher = hooks["hooks"][name][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        let mut child = bash(launcher)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let payload = json!({"hook_event_name":name, "session_id":"linux", "cwd":root,
            "tool_name":tool, "tool_input":{"command":cmd}});
        write!(child.stdin.take().unwrap(), "{payload}").unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
        reply["hookSpecificOutput"].clone()
    };
    assert_eq!(
        event("SessionStart", "", "")["hookEventName"],
        "SessionStart"
    );
    let request = "@st session text label it's here ’ $(touch bad) `touch bad`";
    let rewrite = event("PreToolUse", "Bash", request);
    let command = rewrite["updatedInput"]["command"].as_str().unwrap();
    let result = bash(command).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(!root.join("bad").exists());
    let patch = "*** Begin Patch\n*** Add File: a\n+@st label\n*** End Patch";
    assert_eq!(
        event("PreToolUse", "apply_patch", patch)["updatedInput"]["command"],
        patch.replace("@st label", "it's here ’ $(touch bad) `touch bad`")
    );
    let dir = root.join(format!(
        "supertoken-{}",
        rustix::process::geteuid().as_raw()
    ));
    assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    std::fs::rename(&dir, root.join("other")).unwrap();
    symlink(root.join("other"), dir).unwrap();
    assert!(!bash(command).output().unwrap().status.success());
}
