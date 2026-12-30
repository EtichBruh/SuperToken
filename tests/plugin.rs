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

// Codex uses PowerShell 7. Fall back to 5.1 on Windows machines without it.
fn powershell() -> &'static str {
    let probe = Command::new("pwsh")
        .args(["-NoProfile", "-Command", "exit"])
        .output();
    if cfg!(windows) && probe.is_err() {
        "powershell"
    } else {
        "pwsh"
    }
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
        ("@st batch source cmd", "[2 cmd]"),
    ] {
        let reply = send(root, "PreToolUse", "Bash", query);
        let hook = &reply["hookSpecificOutput"];
        assert_eq!(hook["permissionDecision"], "allow");
        let command = hook["updatedInput"]["command"].as_str().unwrap();
        assert!(!command.contains("SHOULD_NOT_RUN"));
        assert_eq!(send(root, "PreToolUse", "Bash", command), json!({}));
        let result = Command::new(powershell())
            .current_dir(root)
            .env("SUPERTOKEN_DICTIONARY", "")
            .env("SUPERTOKEN_SESSION_DIR", root)
            .args(["-NoProfile", "-NonInteractive", "-Command", command])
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
    assert!(!root.join("data").exists());
    for i in 1..=5 {
        let reply = send(root, "PreToolUse", "Bash", "git diff --cached --stat");
        assert_eq!(
            reply["hookSpecificOutput"]["additionalContext"].is_string(),
            i == 3
        );
    }
    assert_eq!(
        std::fs::read(root.join("data/counts/fixture-indexstat")).unwrap(),
        [3]
    );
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
    assert!(ask("read file.txt 2 1").contains("accept"));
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
        let out = Command::new(powershell())
            .current_dir(root)
            .env("SUPERTOKEN_SESSION_DIR", root)
            .env("SUPERTOKEN_DICTIONARY", "")
            .args(["-NoProfile", "-NonInteractive", "-Command", cmd])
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
            |row| row.get::<_, usize>(0)
        )
        .unwrap(),
        0
    );
}
