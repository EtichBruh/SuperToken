//! Replay real host payloads against the plugin executable in isolated workspaces.
use rusqlite::Connection;
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use tempfile::tempdir;

fn cli(root: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_st"));
    c.current_dir(root)
        .env("SUPERTOKEN_DICTIONARY", "")
        .env("SUPERTOKEN_SESSION_DIR", root.parent().unwrap());
    c
}

fn observe(root: &Path, host: &str, sid: &str, cmd: &str) -> Option<String> {
    let mut c = cli(root);
    c.arg("hook");
    if host != "Codex" {
        c.arg("claude");
    }
    let mut proc = c
        .stdout(Stdio::piped())
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let request = json!({"cwd":root,"session_id":sid,"hook_event_name":"PreToolUse",
        "tool_name":if host=="Codex" {"Bash"} else {host},
        "tool_input":{"command":cmd},"tool_response":"never store this"});
    write!(proc.stdin.take().unwrap(), "{request}").unwrap();
    let result = proc.wait_with_output().unwrap();
    assert!(result.status.success());
    let reply: Value = serde_json::from_slice(&result.stdout).unwrap();
    if reply == json!({}) {
        return None;
    }
    let tip = reply["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert_eq!(
        reply,
        json!({"hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":tip}})
    );
    Some(tip.into())
}

fn ask(root: &Path, id: &str, line: &str) -> String {
    let out = cli(root).args(["plugin", id, line]).output().unwrap();
    assert!(
        out.status.success(),
        "{line}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

fn workspace(dir: &Path, name: &str) -> std::path::PathBuf {
    let root = dir.join(name);
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Met.txt"), "one\ntwo\nthree\nfour\nfive\n").unwrap();
    root
}

#[test]
fn learns_varying_ranges_then_binds_and_reuses_without_replaying() {
    let d = tempdir().unwrap();
    let root = workspace(d.path(), "repo");
    for (host, id) in [
        ("Codex", "same"),
        ("PowerShell", "claude_same"),
        ("Bash", "claude_bash"),
    ] {
        let session = id.strip_prefix("claude_").unwrap_or(id);
        let file = "docs/requirements/coursework/reference/Met.txt";
        let target = root.join(file);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::copy(root.join("Met.txt"), &target).unwrap();
        for start in 1..=4 {
            let cmd = if host == "Bash" || (host == "Codex" && !cfg!(windows)) {
                format!("sed -n '{start},{}p' {file}", start + 1)
            } else {
                format!(
                    "Get-Content -LiteralPath '{file}' | Select-Object -Skip {} -First 2",
                    start - 1
                )
            };
            let tip = observe(&root, host, session, &cmd);
            if start != 3 {
                assert_eq!(tip, None);
                continue;
            }
            let tip = tip.unwrap();
            let bind = tip.split_once("@st ").unwrap().1;
            assert_eq!(bind, format!("bind met read {file} -- 3 2"));
            // Hooks only suggested the call. Nothing is bound yet.
            assert!(!ask(&root, id, "list aliases").contains("aliases met "));
            assert_eq!(ask(&root, id, bind), "three\nfour\n");
            assert_eq!(ask(&root, id, "met 5 1"), "five\n");
            assert!(!root.join(".supertoken.toml").exists());
        }
    }
}

// Exercise the PowerShell parser through Claude Code on Bash-based Codex hosts.
fn powershell_event(root: &Path, id: &str, cmd: &str) -> Option<String> {
    let host = if cfg!(windows) { "Codex" } else { "PowerShell" };
    observe(root, host, id, cmd)
}

fn powershell_request(root: &Path, id: &str, request: &str) -> String {
    if cfg!(windows) {
        ask(root, id, request)
    } else {
        ask(root, &format!("claude_{id}"), request)
    }
}

#[test]
fn learns_met_example_respects_threshold_off_clear_and_workspace() {
    let d = tempdir().unwrap();
    let a = workspace(d.path(), "a");
    let b = workspace(d.path(), "b");
    let cmd = "Get-Content Met.txt | Select-Object -Skip 38 -First 29";
    let see = |root: &Path| powershell_event(root, "s_1", cmd);
    powershell_request(&a, "s_1", "suggest 2");
    assert_eq!(see(&a), None);
    assert_eq!(see(&b), None);
    assert_eq!(
        see(&a).unwrap(),
        "Next use: @st bind met read Met.txt -- 39 29"
    );
    assert_eq!(see(&a), None);
    assert_eq!(see(&b), None);
    powershell_request(&a, "s_1", "suggest off");
    for _ in 0..4 {
        assert_eq!(see(&a), None);
    }
    assert!(see(&b).is_some());
    powershell_request(&a, "s_1", "suggest 2");
    assert_eq!(see(&a), None);
    assert!(see(&a).is_some());
    powershell_request(&a, "s_1", "session clear");
    assert_eq!(see(&a), None);
    assert_eq!(see(&a), None);
    assert!(see(&a).is_some());
}

#[test]
fn points_to_available_binding_and_avoids_name_collisions() {
    let d = tempdir().unwrap();
    let root = workspace(d.path(), "a");
    std::fs::write(
        root.join(".supertoken.toml"),
        "[paths]\nm='Met.txt'\n[aliases]\nmet='read m'\n",
    )
    .unwrap();
    let see = || {
        powershell_event(
            &root,
            "chat",
            "Get-Content .\\Met.txt | Select-Object -Skip 1 -First 2",
        )
    };
    assert_eq!(see().unwrap(), "Shortcut: @st met 2 2");
    for _ in 0..2 {
        assert!(see().is_none());
    }
    powershell_request(&root, "chat", "session clear");
    std::fs::write(
        root.join(".supertoken.toml"),
        "[text]\nmet='do not replace'\n",
    )
    .unwrap();
    for _ in 0..2 {
        assert!(see().is_none());
    }
    let tip = see().unwrap();
    let bind = tip.split_once("@st ").unwrap().1;
    assert!(bind.starts_with("bind metr "));
    assert_eq!(powershell_request(&root, "chat", bind), "two\nthree\n");
    assert_eq!(powershell_request(&root, "chat", "met"), "do not replace");
}

#[test]
fn unsupported_shell_input_is_ignored_and_passive_data_is_bounded() {
    let d = tempdir().unwrap();
    let root = workspace(d.path(), "repo");
    // Passive mode retains the standalone-only 0.5 recognizer.
    std::fs::write(root.join(".supertoken.toml"), "[behavior]\nmode='passive'").unwrap();
    let see = |cmd: &str| powershell_event(&root, "privacy", cmd);
    for cmd in [
        "Get-Content ../Met.txt",
        "Get-Content .env -Raw",
        "Get-Content secret.txt -Tail 10",
        "Get-Content Met.txt; Write-Output unsafe",
        "Get-Content $file -Raw",
        "Get-Content *.txt",
        "Get-Content 'Met.txt' | Select-Object -Skip 1 -First 0",
        "Get-Content Met.txt | Set-Content other.txt",
        "git status",
        "git diff --cached",
        "Get-Content Met.txt\nGet-Content another.txt",
        "Write-Host 'Get-Content Met.txt'",
    ] {
        assert_eq!(see(cmd), None, "{cmd}");
    }
    let db = d.path().join("supertoken-sessions-v1.sqlite3");
    assert!(!db.exists());
    for term in ["OnePrivateTerm", "AnotherTerm", "DifferentText"] {
        let result = see(&format!(
            "Select-String -SimpleMatch -LiteralPath Met.txt -Pattern {term}"
        ));
        if term == "DifferentText" {
            assert!(result.unwrap().ends_with("match Met.txt -- TERM"));
        } else {
            assert!(result.is_none());
        }
    }
    let bytes = std::fs::read(&db).unwrap();
    for private in [
        "Met.txt",
        "OnePrivateTerm",
        "never store this",
        "privacy",
        "DifferentText",
    ] {
        assert!(
            !bytes
                .windows(private.len())
                .any(|part| part == private.as_bytes())
        );
    }
    for i in 0..70 {
        assert!(see(&format!("Get-Content file{i}.txt -Tail 3")).is_none());
    }
    let db = Connection::open(db).unwrap();
    let size = || {
        db.query_row("SELECT COUNT(*) FROM passive", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
    };
    assert_eq!(size(), 64);
    db.execute("UPDATE passive SET updated=0", []).unwrap();
    see("Get-Content Met.txt -Tail 3");
    assert_eq!(size(), 1);
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(see("Get-Content Met.txt -Tail 3"), None);
    db.execute_batch("ROLLBACK").unwrap();
    powershell_request(&root, "privacy", "suggest off");
    assert_eq!(size(), 0);
}

#[test]
fn concurrent_passive_events_announce_once() {
    let d = tempdir().unwrap();
    let root = workspace(d.path(), "work");
    powershell_request(&root, "concurrent", "suggest 2");
    let hits = std::thread::scope(|s| {
        let workers: Vec<_> = (0..8)
            .map(|_| {
                s.spawn(|| {
                    powershell_event(
                        &root,
                        "concurrent",
                        "Get-Content Met.txt | Select-Object -First 2",
                    )
                })
            })
            .collect();
        workers
            .into_iter()
            .filter_map(|w| w.join().unwrap())
            .count()
    });
    assert_eq!(hits, 1);
}

#[test]
fn learns_only_the_known_runtime_prefix_without_storing_arguments() {
    let d = tempdir().unwrap();
    let root = workspace(d.path(), "repo");
    let python = "$env:PYTHONUTF8=1; $env:PYTHONIOENCODING='utf-8'; & ~/.cache/codex-runtimes/codex-primary-runtime/dependencies/python/python.exe";
    for i in 1..=4 {
        let cmd = format!("{python} private{i}.py");
        let hint = powershell_event(&root, "runtime", &cmd);
        if i == 3 {
            assert_eq!(
                hint.unwrap(),
                "Reuse the Python prefix: @st run {codexpy} SCRIPT.py"
            );
        } else {
            assert!(hint.is_none());
        }
        assert!(observe(&root, "Bash", "runtime", &cmd).is_none());
    }
    let bytes = std::fs::read(d.path().join("supertoken-sessions-v1.sqlite3")).unwrap();
    assert!(!bytes.windows(7).any(|s| s == b"private"));
}
