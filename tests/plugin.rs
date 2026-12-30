use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use tempfile::tempdir;

fn send(root: &Path, event: &str, tool: &str, command: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_st"))
        .arg("hook")
        .env("SUPERTOKEN_DICTIONARY", "")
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

#[test]
fn shell_expands_through_bundled_cli_and_keeps_data_literal() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    std::fs::write(root.join(".supertoken.toml"),
        "[paths]\nexample='example file.txt'\n[aliases]\nsource='raw example'\n[text]\ncmd='Write-Output SHOULD_NOT_RUN'").unwrap();
    std::fs::write(root.join("example file.txt"), "literal $test\n").unwrap();
    for (query, expected) in [
        ("st source", "literal $test"),
        ("st raw example", "literal $test"),
        ("st cmd", "Write-Output SHOULD_NOT_RUN"),
        ("st batch source cmd", "[2 cmd]"),
    ] {
        let reply = send(root, "PreToolUse", "Bash", query);
        let hook = &reply["hookSpecificOutput"];
        assert_eq!(hook["permissionDecision"], "allow");
        let command = hook["updatedInput"]["command"].as_str().unwrap();
        assert!(!command.contains("SHOULD_NOT_RUN"));
        let result = Command::new("pwsh")
            .current_dir(root)
            .env("SUPERTOKEN_DICTIONARY", "")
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
        "echo st status",
        ".\\st raw engine",
        "status",
        "git diff; echo st",
    ] {
        assert_eq!(send(root, "PreToolUse", "Bash", cmd), json!({}));
    }
    assert_eq!(
        send(root, "PreToolUse", "mcp__test__tool", "st status"),
        json!({})
    );
    for cmd in [
        "st status; echo bad",
        "st raw ../file",
        "st session text word x",
        "st project aliases a status",
        "st write result.txt struct Cat",
        "st batch status global",
        "st --root elsewhere status",
        "st hook",
        "st status\nst log",
        "st missing",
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
    assert_eq!(send(root, "PostToolUse", "Bash", "echo private"), json!({}));
    assert!(!root.join("data").exists());
    for i in 1..=5 {
        let reply = send(root, "PostToolUse", "Bash", "git diff --cached --stat");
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
