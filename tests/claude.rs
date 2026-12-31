use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::tempdir;

fn event(root: &Path, name: &str, tool: &str, input: Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_st"))
        .args(["hook", "claude"])
        .env("SUPERTOKEN_DICTIONARY", "")
        .env("SUPERTOKEN_SESSION_DIR", root)
        .env("CLAUDE_PLUGIN_DATA", root.join("data"))
        .env_remove("PLUGIN_DATA")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = json!({"hook_event_name":name,"session_id":"fixture","cwd":root,
        "tool_name":tool,"tool_input":input});
    write!(child.stdin.take().unwrap(), "{request}").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

fn pre(root: &Path, tool: &str, input: Value) -> Value {
    event(root, "PreToolUse", tool, input)["hookSpecificOutput"].clone()
}

// On Windows a bare "bash" can be WSL, so use the one shipped with Git.
fn bash() -> PathBuf {
    if !cfg!(windows) {
        return "bash".into();
    }
    let out = Command::new("git").arg("--exec-path").output().unwrap();
    let core = PathBuf::from(String::from_utf8(out.stdout).unwrap().trim());
    core.ancestors()
        .map(|dir| dir.join("bin/bash.exe"))
        .find(|path| path.is_file())
        .expect("Git Bash")
}

// Every shell Claude Code may use for the tool on this machine.
fn shells() -> Vec<(&'static str, PathBuf, &'static [&'static str])> {
    const PS: &[&str] = &["-NoProfile", "-NonInteractive", "-Command"];
    let mut found: Vec<(_, _, &[&str])> = vec![("Bash", bash(), &["-c"])];
    for name in ["powershell", "pwsh"] {
        let probe = Command::new(name)
            .args(["-NoProfile", "-Command", "exit"])
            .output();
        if probe.is_ok() {
            found.push(("PowerShell", name.into(), PS));
        }
    }
    found
}

#[test]
fn rewritten_commands_run_in_each_shell_and_stay_literal() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    std::fs::write(
        root.join(".supertoken.toml"),
        "[paths]\nexample='example file.txt'\n[aliases]\nsource='raw example'\n[text]\ncmd='echo SHOULD_NOT_RUN'",
    )
    .unwrap();
    std::fs::write(root.join("example file.txt"), "literal $test\n").unwrap();
    let nasty =
        r#"it's $(throw 2) `id` "two words" %22 %PATH% \"x\" /usr/bin a=/etc:/tmp; @@st status \"#;
    let expand = format!("@st expand {nasty}");
    let literal = nasty.replace("@@", "@");
    for (tool, program, args) in shells() {
        for (line, expected) in [
            ("@st source", "literal $test"),
            ("@st inter echo  cmd", "echo  echo SHOULD_NOT_RUN"),
            ("@st inter example\n @example", "example file.txt\n example"),
            ("  @st batch source cmd", "[2 cmd]\necho SHOULD_NOT_RUN"),
            ("@st batch\nraw example\nexpand hi", "[2 expand]\nhi"),
            (expand.as_str(), literal.as_str()),
            ("@st files", "example file.txt"),
            ("@@st status it's", "@st status it's"),
        ] {
            let hook = pre(root, tool, json!({"command": line}));
            assert_eq!(hook["permissionDecision"], "allow", "{line}");
            let command = hook["updatedInput"]["command"].as_str().unwrap();
            assert_eq!(pre(root, tool, json!({"command": command})), Value::Null);
            let out = Command::new(&program)
                .current_dir(root)
                .env("SUPERTOKEN_DICTIONARY", "")
                .env("SUPERTOKEN_SESSION_DIR", root)
                .args(args)
                .arg(command)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
            assert!(
                out.status.success() && text.contains(expected),
                "{program:?} {line}\n{command}\n{text}\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

#[test]
fn shell_input_is_preserved_and_dictionary_writes_ask() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    for tool in ["Bash", "PowerShell"] {
        let input = json!({"command":"@st status","timeout":9000,"run_in_background":true,
            "description":"Show status"});
        let mut updated = pre(root, tool, input.clone())["updatedInput"].clone();
        assert_ne!(updated["command"], input["command"]);
        updated["command"] = input["command"].clone();
        assert_eq!(updated, input);
        for (line, decision) in [
            ("@st session text a b", "allow"),
            ("@st bind recent log 5", "allow"),
            ("@st project text a b", "ask"),
            ("@st global text a b", "ask"),
            ("@st bind project recent log 5", "ask"),
            ("@st  bind  global recent log 5", "ask"),
            ("@st raw a; echo bad", "allow"),
            ("@st write result.txt struct Cat", "deny"),
            ("@st plugin test status", "deny"),
            ("@st --root elsewhere status", "deny"),
            ("@st hook claude", "deny"),
            ("@st status\nst log", "deny"),
        ] {
            let hook = pre(root, tool, json!({"command": line}));
            assert_eq!(hook["permissionDecision"], decision, "{tool} {line}");
        }
        for line in [
            "git status",
            "st status",
            "git @st status",
            "echo '@st status'",
        ] {
            assert_eq!(pre(root, tool, json!({"command": line})), Value::Null);
        }
    }
    let mcp = json!({"command":"@st status"});
    assert_eq!(pre(root, "mcp__test__tool", mcp), Value::Null);
    assert!(!root.join(".supertoken.toml").exists());
}

#[test]
fn write_and_edit_expand_whole_lines_and_ask() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    std::fs::write(
        root.join(".supertoken.toml"),
        "[text]\ntwo=\"one\\n\\n@st two\\n\"",
    )
    .unwrap();
    let body = |text: &str| {
        let input = json!({"file_path":"C:\\x.cs","content":text});
        let hook = pre(root, "Write", input);
        assert_eq!(hook["permissionDecision"], "ask", "{text}");
        assert_eq!(hook["updatedInput"]["file_path"], "C:\\x.cs");
        hook["updatedInput"]["content"].as_str().unwrap().to_owned()
    };
    let record = "public sealed record New(int Id, string Name);";
    assert_eq!(
        body("a {\n  @st record New\n}\n"),
        format!("a {{\n  {record}\n}}\n")
    );
    // Line endings, a missing final newline and generated markers stay as written.
    assert_eq!(body("\t@st two"), "\tone\n\n\t@st two");
    assert_eq!(body("@st two\r\nz"), "one\r\n\r\n@st two\r\nz");
    assert_eq!(body(" @@st two\n@st two\n"), " @st two\none\n\n@st two\n");

    let edit = json!({"file_path":"x.cs","old_string":"@st record Old\nend",
        "new_string":"@st record Old\n@st record New\nend","replace_all":true});
    let hook = pre(root, "Edit", edit.clone());
    let mut expected = edit;
    expected["new_string"] = format!("@st record Old\n{record}\nend").into();
    assert_eq!(hook["permissionDecision"], "ask");
    assert_eq!(hook["updatedInput"], expected);

    for same in [
        json!({"file_path":"x","old_string":"@st record Old","new_string":"@st record Old\nx"}),
        json!({"file_path":"x","old_string":"@st record Old","new_string":"gone"}),
    ] {
        assert_eq!(pre(root, "Edit", same), Value::Null);
    }
    for plain in ["call @st record A", "@decorator\n@stats x\n", ""] {
        assert_eq!(pre(root, "Write", json!({"content": plain})), Value::Null);
    }
    for bad in ["status", "missing", "struct Invalid-Name"] {
        let hook = pre(root, "Write", json!({"content": format!("@st {bad}\n")}));
        assert_eq!(hook["permissionDecision"], "deny");
        let reason = hook["permissionDecisionReason"].as_str().unwrap();
        assert!(reason.contains("@@st"), "{reason}");
    }
}

#[test]
fn guidance_and_counters_use_claude_names() {
    let fixture = tempdir().unwrap();
    let root = fixture.path();
    let start = event(root, "SessionStart", "", json!({}));
    let text = start["hookSpecificOutput"]["additionalContext"].as_str();
    assert!(text.unwrap().contains("Edit new_string"));
    assert_eq!(event(root, "PostToolUse", "Bash", json!({})), json!({}));
    for _ in 0..4 {
        let reply = pre(root, "PowerShell", json!({"command":"git status -sb"}));
        assert_eq!(reply, Value::Null);
    }
    for i in 1..=4 {
        let hook = pre(root, "Bash", json!({"command":"git diff --cached --stat"}));
        assert_eq!(hook["additionalContext"].is_string(), i == 3);
    }
    assert!(!root.join("data/counts").exists());
}

#[test]
fn shipped_plugin_files_launch_the_claude_hook() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("claude");
    let read = |path: &str| -> Value {
        serde_json::from_slice(&std::fs::read(root.join(path)).unwrap()).unwrap()
    };
    let entry = &read(".claude-plugin/marketplace.json")["plugins"][0];
    let dir = entry["source"].as_str().unwrap();
    let manifest = read(&format!("{dir}/.claude-plugin/plugin.json"));
    assert_eq!(manifest["name"], entry["name"]);
    let hooks = &read(&format!("{dir}/hooks/hooks.json"))["hooks"];
    for name in ["SessionStart", "PreToolUse"] {
        let hook = &hooks[name][0]["hooks"][0];
        assert_eq!(hook["command"], "${CLAUDE_PLUGIN_ROOT}/bin/st.exe");
        assert_eq!(hook["args"], json!(["hook", "claude"]));
    }
    assert_eq!(
        hooks["PreToolUse"][0]["matcher"],
        "Bash|PowerShell|Write|Edit"
    );
}

#[test]
fn duplicate_edit_lines_and_interpolation_preserve_context() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join(".supertoken.toml"),
        "[text]\nlabel='inner {label}'",
    )
    .unwrap();
    let write = pre(
        root,
        "Write",
        json!({"file_path":"x","content":"  @st inter say  label\r\n"}),
    );
    assert_eq!(write["updatedInput"]["content"], "  say  inner {label}\r\n");
    let old = "@st struct Foo";
    let edit = json!({"file_path":"x","old_string":old,"new_string":format!("{old}\n{old}\n@st inter @label label\n@st fmt Hello  {{label}}")});
    let result = pre(root, "Edit", edit);
    let output = result["updatedInput"]["new_string"].as_str().unwrap();
    assert!(output.starts_with("@st struct Foo\n#[derive"));
    assert!(output.ends_with("label inner {label}\nHello  inner {label}"));
    assert_eq!(output.matches("pub struct Foo").count(), 1);
    for (tool, program, args) in shells() {
        let cmd = pre(root, tool, json!({"command":"@st stats"}));
        let out = Command::new(program)
            .current_dir(root)
            .env("SUPERTOKEN_SESSION_DIR", root)
            .env("SUPERTOKEN_DICTIONARY", "")
            .args(args)
            .arg(cmd["updatedInput"]["command"].as_str().unwrap())
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("4 markers"));
    }
    let manifest: Value =
        serde_json::from_str(include_str!("../claude/.claude-plugin/marketplace.json")).unwrap();
    assert!(manifest.get("description").is_none());
    assert!(manifest["metadata"]["description"].is_string());
}

#[test]
fn inline_code_is_limited_to_new_text_and_shell_rewrites_ask() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join(".supertoken.toml"), "[text]\npart='new'\n").unwrap();
    let edit = pre(
        root,
        "Edit",
        json!({"old_string":"print('@st{part}')","new_string":"print('@st{part}')\nprint('@st{part}')"}),
    );
    assert_eq!(edit["updatedInput"]["old_string"], "print('@st{part}')");
    assert_eq!(
        edit["updatedInput"]["new_string"],
        "print('@st{part}')\nprint('new')"
    );
    let write = pre(
        root,
        "Write",
        json!({"file_path":"demo.py","content":"print('@st{part}', '@@st{part}')\r\n"}),
    );
    assert_eq!(
        write["updatedInput"]["content"],
        "print('new', '@st{part}')\r\n"
    );
    let save = Command::new(env!("CARGO_BIN_EXE_st"))
        .current_dir(root)
        .env("SUPERTOKEN_DICTIONARY", "")
        .env("SUPERTOKEN_SESSION_DIR", root)
        .args(["plugin", "claude_fixture", "session text greeting hello"])
        .output()
        .unwrap();
    assert!(save.status.success());
    for (tool, program, args) in shells() {
        let cmd = if tool == "Bash" {
            "printf '%s' '{greeting}'"
        } else {
            "Write-Output '{greeting}'"
        };
        let result = pre(
            root,
            tool,
            json!({"command":format!("@st run {cmd}"),"timeout":5000}),
        );
        assert_eq!(result["permissionDecision"], "ask");
        assert_eq!(result["updatedInput"]["timeout"], 5000);
        let rewritten = result["updatedInput"]["command"].as_str().unwrap();
        assert_eq!(rewritten, cmd.replace("{greeting}", "hello"));
        let out = Command::new(program)
            .args(args)
            .arg(rewritten)
            .current_dir(root)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hello");
        assert_eq!(
            pre(root, tool, json!({"command":"@st run {part}"}))["permissionDecision"],
            "deny"
        );
    }
}
