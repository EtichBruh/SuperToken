use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use supertoken::{Plan, Session};
use tempfile::{TempDir, tempdir};

fn fixture() -> TempDir {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join(".supertoken.toml"),
        r#"
[paths]
player = "Player.cs"
world = "World Map.cs"
[aliases]
newfiles = "changed main"
[boilerplate]
model = "class {{name}} {}\n"
[text]
notice = "exact  text\n"
"#,
    )
    .unwrap();
    dir
}

fn cli(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_st"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

#[test]
fn exact_snippets_and_create_only() {
    let root = fixture();
    let dir = root.path();
    assert_eq!(ok(cli(dir, &["notice"])), "exact  text\n");
    assert_eq!(ok(cli(dir, &["model", "Cat"])), "class Cat {}\n");
    assert!(ok(cli(dir, &["record", "Fish"])).contains("record Fish"));
    ok(cli(dir, &["write", "Cat.cs", "model", "Cat"]));
    assert!(
        !cli(dir, &["write", "Cat.cs", "model", "Dog"])
            .status
            .success()
    );
    assert_eq!(
        fs::read_to_string(dir.join("Cat.cs")).unwrap(),
        "class Cat {}\n"
    );
    assert!(
        !cli(dir, &["write", "../other.cs", "model", "Cat"])
            .status
            .success()
    );
    assert!(!cli(dir, &["write", "bad.cs", "status"]).status.success());
}

#[test]
fn fill_keeps_each_argument_in_its_original_slot() {
    let dir = fixture();
    let mut s = Session::open(dir.path()).unwrap();
    for (name, value) in [
        ("branch", "main"),
        ("kind", "Player"),
        ("bad", "main world"),
        ("path", "World Map.cs"),
        ("verb", "log"),
    ] {
        s.request(&["remember", "text", name, value], true).unwrap();
    }
    assert_eq!(
        s.resolve(&["fill", "changed", "@branch", "@path"]).unwrap(),
        s.resolve(&["changed", "main", "world"]).unwrap()
    );
    assert_eq!(
        s.resolve(&["fill", "model", "I@kind"]).unwrap(),
        Plan::Snippet("class IPlayer {}\n".into())
    );
    assert!(s.resolve(&["fill", "diff", "@bad"]).is_err());
    assert!(s.resolve(&["fill", "@verb", "1"]).is_err());
    assert!(s.resolve(&["fill", "git", "@verb", "1"]).is_err());
}

#[test]
fn text_expands_once_only_on_request() {
    let dir = fixture();
    let mut session = Session::open(dir.path()).unwrap();
    session
        .request(&["remember", "text", "literal", "@notice"], true)
        .unwrap();
    assert_eq!(
        session
            .resolve(&["expand", "@@notice @notice@literal"])
            .unwrap(),
        Plan::Snippet("@notice exact  text\n@notice".into())
    );
    assert!(session.resolve(&["expand", "@missing"]).is_err());
    assert!(session.resolve(&["expand", "@player"]).is_err());
    assert!(session.resolve(&["expand", "@status"]).is_err());
}

#[test]
fn deterministic_bindings_and_invalid_requests() {
    let dir = fixture();
    let mut s = Session::open(dir.path()).unwrap();
    let expected = s.resolve(&["changed", "main", "player"]).unwrap();
    assert_eq!(
        expected,
        s.resolve(&["git", "changed", "main", "Player.cs"]).unwrap()
    );
    assert_eq!(expected, s.resolve(&["newfiles", "player"]).unwrap());
    assert!(matches!(expected, Plan::Git(_)));
    for line in [
        "changed -a",
        "diff foo..bar",
        "status extra",
        "diff main typo",
        "read ../x",
        "log 0",
        "read world 2 0",
        "read world 3 999999",
        "model A-B",
        "pwsh diff main",
        "nope",
    ] {
        assert!(
            s.resolve(&line.split_whitespace().collect::<Vec<_>>())
                .is_err(),
            "{line}"
        );
    }
    assert!(s.request(&["leave", "git", "missing"], true).is_err());
    assert!(s.resolve(&["newfiles"]).is_ok());
    for group in ["paths", "git", "aliases"] {
        s.request(&["leave", group], true).unwrap();
        assert!(s.resolve(&["newfiles", "player"]).is_err());
        s.request(&["use", group], true).unwrap();
        assert_eq!(expected, s.resolve(&["newfiles", "player"]).unwrap());
    }
}

#[test]
fn rejects_broken_manifests() {
    let dir = fixture();
    for config in [
        "[paths]\nfoo='../x'",
        "[text]\nstat='collision'",
        "[text]\nrecord='builtin'",
        "[aliases]\nfoo='foo'",
        "[bad]\nkey='value'",
        "[text]\na='x'\n[paths]\na='y'",
    ] {
        fs::write(dir.path().join(".supertoken.toml"), config).unwrap();
        assert!(Session::open(dir.path()).is_err(), "{config}");
    }
}

#[test]
fn pwsh_ranges_and_literal_data() {
    let root = fixture();
    let dir = root.path();
    fs::write(dir.join("World Map.cs"), "first\nПривет [x] $foo\nlast\n").unwrap();
    assert_eq!(
        ok(cli(dir, &["read", "world", "2", "1"])),
        "Привет [x] $foo\n"
    );
    assert_eq!(
        ok(cli(dir, &["match", "world", "[x] $foo"])),
        "2: Привет [x] $foo\n"
    );
    assert_eq!(ok(cli(dir, &["tail", "World Map.cs", "1"])), "last\n");
    assert!(ok(cli(dir, &["files"])).contains("World Map.cs"));
    assert!(!cli(dir, &["read", "missing.cs"]).status.success());
}

#[test]
fn git_matches_native_for_twelve_variants_and_live_changes() {
    let root = fixture();
    let dir = root.path();
    let git = |args: &[&str]| {
        ok(Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=SuperToken Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .output()
            .unwrap())
    };
    git(&["init", "-b", "main"]);
    for (branch, name, value) in [
        ("main", "Player.cs", "v1"),
        ("dev", "World Map.cs", "v2"),
        ("topic", "Player.cs", "v3"),
    ] {
        if branch != "main" {
            git(&["switch", "-c", branch]);
        }
        fs::write(dir.join(name), format!("{value}\n")).unwrap();
        git(&["add", "--", name]);
        git(&["commit", "-m", value]);
    }
    for (verb, flag) in [("changed", "--name-only"), ("stat", "--stat"), ("diff", "")] {
        for branch in ["main", "dev"] {
            for (key, name) in [("player", "Player.cs"), ("world", "World Map.cs")] {
                let range = format!("{branch}...HEAD");
                let mut args = vec!["diff"];
                if !flag.is_empty() {
                    args.push(flag);
                }
                args.extend([range.as_str(), "--", name]);
                assert_eq!(
                    ok(cli(dir, &[verb, branch, key])),
                    git(&args),
                    "{verb} {branch} {key}"
                );
            }
        }
    }
    assert_eq!(
        ok(cli(dir, &["log", "2"])),
        git(&["log", "--oneline", "-n", "2"])
    );
    assert_eq!(
        ok(cli(dir, &["status"])),
        git(&["status", "--short", "--branch"])
    );
    fs::write(dir.join("World Map.cs"), "edited\n").unwrap();
    assert_eq!(
        ok(cli(dir, &["work", "world"])),
        git(&["diff", "--", "World Map.cs"])
    );
    git(&["add", "World Map.cs"]);
    assert_eq!(ok(cli(dir, &["staged"])), git(&["diff", "--cached"]));
    git(&["commit", "-m", "next"]);
    assert_eq!(ok(cli(dir, &["changed", "dev", "world"])), "World Map.cs\n");
    assert_eq!(cli(dir, &["diff", "missing"]).status.code(), Some(128));
}
