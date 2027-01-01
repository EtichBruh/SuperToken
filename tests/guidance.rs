//! Exercise the public hooks in separate processes, including persisted state.
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use tempfile::TempDir;

const FILE: &str = "some/long/workspace/module/test_fixture.txt";
const DICT: &str = "[paths]\nfixture = 'some/long/workspace/module/test_fixture.txt'\n[aliases]\nrows = 'read fixture'\nending = 'tail fixture'\nwhole = 'raw fixture'\n[text]\nprivateword = 'never show this'\n";

struct Repo(TempDir);

impl Repo {
    fn new(options: &str) -> Self {
        let r = Self(tempfile::tempdir().unwrap());
        fs::create_dir_all(r.0.path().join("some/long/workspace/module")).unwrap();
        r.set(options);
        r.write("first line with enough useful content to make compact output worthwhile\nsecond line with enough useful content to make compact output worthwhile\nlast\n");
        r
    }
    fn set(&self, options: &str) {
        fs::write(
            self.0.path().join(".supertoken.toml"),
            format!("{DICT}\n[behavior]\n{options}"),
        )
        .unwrap();
    }
    fn write(&self, text: &str) {
        fs::write(self.0.path().join(FILE), text).unwrap();
    }
    fn cli(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_st"));
        c.current_dir(self.0.path())
            .env("SUPERTOKEN_DICTIONARY", "")
            .env("SUPERTOKEN_SESSION_DIR", self.0.path());
        c
    }
    fn ask(&self, line: &str) -> String {
        let out = self
            .cli()
            .args(["plugin", "claude_demo", line])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{line}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
    }
    fn hook(&self, name: &str, cmd: &str) -> Value {
        let event = json!({"hook_event_name":name, "tool_name":"Bash","tool_input":{"command":cmd},"session_id":"demo","cwd":self.0.path()});
        let mut c = self
            .cli()
            .args(["hook", "claude"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        write!(c.stdin.take().unwrap(), "{event}").unwrap();
        let reply = c.wait_with_output().unwrap();
        assert!(reply.status.success());
        let value: Value = serde_json::from_slice(&reply.stdout).unwrap();
        value["hookSpecificOutput"].clone()
    }
    fn pre(&self, cmd: &str) -> Value {
        self.hook("PreToolUse", cmd)
    }
}

#[test]
fn guided_defaults_discover_names_and_recommend_existing_alias_once() {
    let r = Repo::new("");
    let intro = r.hook("SessionStart", "")["additionalContext"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        intro.contains("rows")
            && intro.contains("fixture")
            && !intro.contains("privateword")
            && !intro.contains(FILE)
    );
    let cmd = format!("sed -n '2,3p' {FILE}");
    assert_eq!(r.pre(&cmd)["additionalContext"], "Shortcut: @st rows 2 2");
    assert_eq!(r.pre(&cmd), Value::Null);
    r.ask("rows 1 1");
    let stats = r.ask("stats");
    assert!(
        stats.contains("Supported reads: 3 | optimized 1 | adoption 33%"),
        "{stats}"
    );
    assert!(stats.contains("Missed opportunities: 2 (~") && !stats.contains("2 (~0 input"));
    r.ask("stats reset");
    assert!(r.ask("stats").contains("Supported reads: 0"));
    r.ask("suggest off");
    assert_eq!(r.pre(&format!("cat {FILE}")), Value::Null);
    r.ask("session clear");
    assert!(r.pre(&cmd)["additionalContext"].is_string());
}

#[test]
fn compound_reads_are_suggested_without_replaying_or_echoing_native_code() {
    let r = Repo::new("");
    let cmd = format!("echo 'a; cat {FILE}'; head -40 {FILE} && rg password data\ntail -20 {FILE}");
    let out = r.pre(&cmd);
    assert_eq!(
        out["additionalContext"],
        "For independent reads next time:\n@st batch\nrows 1 40\nending 20"
    );
    assert!(out.get("updatedInput").is_none());
    assert!(r.ask("stats").contains("Missed opportunities: 2"));
    for cmd in [
        format!("echo 'cat {FILE}; tail -8 {FILE}'"),
        format!("cd other; cat {FILE}"),
        format!("printf '%s' $(cat {FILE})"),
        format!("cat <<EOF\ncat {FILE}\nEOF"),
        format!("cat {FILE} | grep value"),
        format!("cat {FILE} > file"),
        format!("head -n +10 {FILE}"),
        format!("tail -n +7 {FILE} | head -n 9000"),
    ] {
        assert_eq!(r.pre(&cmd), Value::Null, "{cmd}");
    }
    assert!(r.ask("stats").contains("Supported reads: 2"));
    for (command, expected) in [
        (
            format!("tail -n +2 {FILE}|head -2"),
            "Shortcut: @st rows 2 2",
        ),
        (
            format!("head -n 3 {FILE} | tail -n +2"),
            "Shortcut: @st rows 2 2",
        ),
    ] {
        r.ask("session clear");
        assert_eq!(r.pre(&command)["additionalContext"], expected);
    }
}

#[test]
fn project_switches_and_session_override() {
    let r = Repo::new("mode='passive'\nsuggest_after=2");
    assert!(
        !r.hook("SessionStart", "")["additionalContext"]
            .as_str()
            .unwrap()
            .contains("rows")
    );
    let cmd = format!("sed -n '1,2p' {FILE}");
    assert_eq!(r.pre(&format!("{cmd}; cat {FILE}")), Value::Null);
    assert_eq!(r.pre(&cmd), Value::Null);
    assert_eq!(r.pre(&cmd)["additionalContext"], "Shortcut: @st rows 1 2");
    assert!(r.ask("suggest").contains("threshold 2"));
    r.ask("suggest 5");
    r.set("discover_project_aliases=false\ndetect_compound_commands=false");
    assert!(r.ask("suggest").contains("threshold 5"));
    assert_eq!(r.pre(&format!("cat {FILE}; tail -2 {FILE}")), Value::Null);
    assert!(
        !r.hook("SessionStart", "")["additionalContext"]
            .as_str()
            .unwrap()
            .contains("rows")
    );
    r.set("prefer_batch=false");
    assert_eq!(
        r.pre(&format!("cat {FILE}; tail -2 {FILE}"))["additionalContext"],
        "Shortcut: @st whole"
    );
    r.set("mode='unknown'");
    assert_eq!(r.pre(&cmd), Value::Null);
    assert!(!r.cli().arg("list").output().unwrap().status.success());
}

#[test]
fn strict_only_denies_profitable_standalone_read_with_working_replacement() {
    let r = Repo::new("mode='strict'");
    let cmd = format!("head -2 {FILE}");
    for _ in 0..2 {
        let result = r.pre(&cmd);
        assert_eq!(result["permissionDecision"], "deny");
        assert!(
            result["permissionDecisionReason"]
                .as_str()
                .unwrap()
                .contains("@st rows 1 2")
        );
    }
    assert!(r.ask("rows 1 2").starts_with("first"));
    assert!(r.ask("stats").contains("strict blocks 2"));
    for cmd in [
        format!("{cmd}; echo completed"),
        format!("rg -inF term {FILE}"),
        format!("tail -n +1 {FILE} | head -2"),
        "git status".into(),
        "cargo test".into(),
        "cat missing.txt".into(),
    ] {
        assert!(r.pre(&cmd)["permissionDecision"].is_null());
    }
    r.ask("leave pwsh");
    assert!(r.pre(&cmd).is_null());
}

#[test]
fn fresh_preserves_exact_reads_detects_overlap_and_reuses_captures() {
    let r = Repo::new("");
    let first = r.ask("rows 1 2");
    assert_eq!(r.ask("rows 1 2"), first);
    let next = r.ask("fresh rows 2 2");
    assert!(
        next.contains("[1/2 unchanged]") && next.contains("3: last") && !next.contains("second"),
        "{next}"
    );
    r.write(&(first.replace("first", "other") + "last\n"));
    let changed = r.ask("fresh rows 1 2");
    assert!(
        changed.contains("1: other") && !changed.contains("second"),
        "{changed}"
    );
    r.ask("capture snapshot whole");
    assert!(r.ask("fresh whole").contains("@st display snapshot"));
    r.write("changed after capture");
    assert_eq!(r.ask("fresh whole"), "changed after capture");
    assert_eq!(r.ask("fresh whole"), "[unchanged]");
    assert!(r.ask("display snapshot").starts_with("other"));
    assert_eq!(
        r.ask("batch\nwhole\nraw fixture"),
        "[1 whole]\nchanged after capture\n[2 raw] = [1]\n"
    );
    assert!(
        !r.cli()
            .args(["plugin", "claude_demo", "fresh status"])
            .output()
            .unwrap()
            .status
            .success()
    );
    r.ask("session clear");
    assert_eq!(r.ask("fresh whole"), "changed after capture");
}

#[test]
fn log_summary_is_bounded_and_keeps_failures_and_totals() {
    let r = Repo::new("");
    r.write(&format!(
        "start\nerror: expected value\n{}test result: FAILED. 2 passed, 1 failed\nend\n",
        "noise\n".repeat(200)
    ));
    let out = r.ask("summary fixture 4");
    assert!(
        out.contains("error: expected value")
            && out.contains("1 failed")
            && out.lines().count() == 5,
        "{out}"
    );
    for arg in ["../outside.log", "./some", "fixture 101"] {
        assert!(
            !r.cli()
                .args(["plugin", "claude_demo", &format!("summary {arg}")])
                .output()
                .unwrap()
                .status
                .success()
        );
    }
}

#[test]
fn regex_reads_capture_groups_context_and_multiline_data_without_execution() {
    let r = Repo::new("");
    r.write("header\nfn alpha()\nfn beta()\nend\ntrailer\n");
    assert_eq!(
        r.ask(r"rx fixture ^fn \w+"),
        "2: fn alpha()\n3: fn beta()\n"
    );
    assert_eq!(r.ask(r"rx -g1 fixture fn (\w+)"), "alpha\nbeta\n");
    assert_eq!(r.ask(r"rx -o fixture \w+\(\)"), "alpha()\nbeta()\n");
    assert_eq!(
        r.ask(r"rx -C1 fixture ^fn"),
        "1: header\n2: fn alpha()\n3: fn beta()\n4: end\n"
    );
    assert_eq!(
        r.ask(r"rx -g1 fixture (?s)header\n(.*?)\nend"),
        "fn alpha()\nfn beta()\n"
    );
    r.ask(r"session text functions fn (\w+)");
    assert_eq!(r.ask("rx -g1 fixture @functions"), "alpha\nbeta\n");
    assert_eq!(
        r.ask(r"bind names rx -g1 fixture -- fn (\w+)"),
        "alpha\nbeta\n"
    );
    assert_eq!(r.ask(r"names fn (a\w+)"), "alpha\n");
    assert!(r.ask(r"rx fixture \$\(touch bad\)").contains("(empty)"));
    assert!(!r.0.path().join("bad").exists());
    for line in [
        "rx ../outside x",
        "rx fixture [",
        "rx -g2 fixture (x)",
        "rx -C21 fixture abc",
        "rx fixture @missing",
        "rx fixture",
    ] {
        assert!(
            !r.cli()
                .args(["plugin", "claude_demo", line])
                .output()
                .unwrap()
                .status
                .success(),
            "{line}"
        );
    }
}

#[test]
fn global_regex_words_work_in_independent_workspaces() {
    let a = Repo::new("");
    let b = Repo::new("");
    let shared = a.0.path().join("global.toml");
    let run = |r: &Repo, line: &str| {
        let out = r
            .cli()
            .env("SUPERTOKEN_DICTIONARY", &shared)
            .args(["plugin", "demo", line])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    run(&a, r"global text fnpattern fn (\w+)");
    run(&a, "global aliases extractnames rx -g1");
    a.write("fn foo()\n");
    b.write("fn bar()\n");
    assert_eq!(run(&a, "extractnames fixture @fnpattern"), "foo\n");
    assert_eq!(run(&b, "extractnames fixture @fnpattern"), "bar\n");
}

#[test]
fn guided_batch_suggests_an_existing_alias_for_a_long_path_once() {
    let r = Repo::new("");
    let cmd = format!("batch\nread {FILE} 2 2\nending 1");
    assert!(r.ask(&cmd).contains("Shortcut: @st rows 2 2"));
    assert!(!r.ask(&cmd).contains("Shortcut:"));
    let shell = format!("rg pattern src/{{a,b}}; head -2 {FILE}");
    assert_eq!(r.pre(&shell)["additionalContext"], "Shortcut: @st rows 1 2");
}

#[test]
#[cfg(target_os = "linux")]
fn linux_stats_use_the_shell_equivalent_and_preserve_config_overrides() {
    let r = Repo::new("suggest_after=4");
    let estimate = r.ask("stats rows 2 2");
    let literal = format!("sed -n '2,3p' '{FILE}'").len().div_ceil(4);
    assert!(
        estimate.contains(&format!("~{literal} literal")),
        "{estimate}"
    );
    assert!(r.ask("suggest").contains("threshold 4"));
    r.set("suggest_after=6");
    assert!(r.ask("suggest").contains("threshold 6"));
}
