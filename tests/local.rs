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
    cli_with_dictionary(root, args, Path::new(""))
}

fn cli_with_dictionary(root: &Path, args: &[&str], dictionary: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_st"))
        .env("SUPERTOKEN_DICTIONARY", dictionary)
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
    let mut s = Session::open_with_dictionary(dir.path(), None).unwrap();
    for (name, value) in [
        ("branch", "main"),
        ("kind", "Player"),
        ("bad", "main world"),
        ("path", "World Map.cs"),
        ("verb", "log"),
    ] {
        s.request(&["session", "text", name, value], true).unwrap();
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
    let mut session = Session::open_with_dictionary(dir.path(), None).unwrap();
    session
        .request(&["session", "text", "literal", "@notice"], true)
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
    let mut s = Session::open_with_dictionary(dir.path(), None).unwrap();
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
        "inspect ignored ../outside",
        "inspect stat --cached extra",
        "inspect push",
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
fn global_dictionary_layers_are_scoped_and_validated() {
    let user = tempdir().unwrap();
    let file = user.path().join("dictionary.toml");
    let project = fixture();
    let other = tempdir().unwrap();
    let here = |args: &[&str]| cli_with_dictionary(project.path(), args, &file);
    assert!(here(&["notice"]).status.success());
    fs::write(
        &file,
        r#"
[aliases]
history = "log 2"
[paths]
manual = "README.md"
[text]
notice = "user"
[boilerplate]
hello = "Hello {{name}}"
"#,
    )
    .unwrap();
    assert_eq!(ok(here(&["notice"])), "exact  text\n");
    assert_eq!(
        ok(cli_with_dictionary(other.path(), &["notice"], &file)),
        "user"
    );
    assert_eq!(ok(here(&["hello", "World"])), "Hello World");
    assert!(ok(here(&["preview", "read", "manual"])).contains("README.md"));
    assert!(ok(here(&["list", "aliases"])).contains("history log 2"));
    assert!(!cli(project.path(), &["history"]).status.success());
    fs::write(&file, "[aliases]\nnotice='log 1'").unwrap();
    assert!(ok(here(&["list"])).contains("notice conflicts"));
    assert!(!here(&["notice"]).status.success());
    assert_eq!(ok(here(&["player"])), "Player.cs");
    for bad in [
        "[aliases]\nx='git push'",
        "[text]\nstatus='shadow'",
        "[text]\nrecord='shadow'",
        "invalid",
    ] {
        fs::write(&file, bad).unwrap();
        assert!(!here(&["list"]).status.success(), "{bad}");
    }
}

#[test]
fn raw_keeps_whitespace_and_checks_workspace() {
    let repo = fixture();
    let dir = repo.path();
    let file = dir.join("World Map.cs");
    for text in ["", "  α\r\n\tβ  \n\n", "no newline", "🌿\n"] {
        fs::write(&file, text).unwrap();
        let out = cli(dir, &["raw", "world"]);
        assert!(out.status.success());
        assert_eq!(out.stdout, text.as_bytes());
    }
    fs::write(&file, "\u{feff}hello").unwrap();
    assert_eq!(ok(cli(dir, &["raw", "World Map.cs"])), "hello");
    let large = "🌿".repeat(17000);
    fs::write(&file, &large).unwrap();
    assert_eq!(ok(cli(dir, &["raw", "world"])), large);
    let mut session = Session::open_with_dictionary(dir, None).unwrap();
    assert!(session.line("raw world").unwrap_err().contains("64 KiB"));
    fs::write(&file, [0xff, 0xff]).unwrap();
    for path in ["world", "../outside.txt", ".", "missing.rs"] {
        assert!(!cli(dir, &["raw", path]).status.success());
    }
}

#[test]
fn session_estimates_and_opt_in_suggestions() {
    let root = fixture();
    let dir = root.path();
    fs::write(dir.join("Player.cs"), "first\nsecond\nthird\n").unwrap();
    let mut s = Session::open_with_dictionary(dir, None).unwrap();
    assert!(s.line("stats").unwrap().contains("0 requests"));
    let estimate = s.line("stats read player 1 1").unwrap();
    assert!(estimate.contains("~4 typed"));
    assert_eq!(
        ok(cli(dir, &["stats", "read", "player", "1", "1"])).trim(),
        estimate.trim()
    );
    assert!(s.line("read missing.txt").is_err());
    assert!(s.line("stats").unwrap().contains("0 requests"));
    assert!(s.line("suggest 1").is_err());
    s.line("suggest 2").unwrap();
    assert_eq!(s.line("read player 1 1").unwrap().trim(), "first");
    assert!(
        s.line("stats").unwrap().contains("returned 6 bytes")
            || s.line("stats").unwrap().contains("returned 7 bytes")
    );
    let hit = s.line("read player 2 1").unwrap();
    assert!(!hit.contains("hint"), "{hit}");
    let hit = s.line("suggest").unwrap();
    assert!(hit.contains("2x aliases \"read player\""), "{hit}");
    assert!(hit.contains("accept 1 NAME"));
    assert!(!s.line("read player 3 1").unwrap().contains("hint"));
    s.line("accept 1 playerlines").unwrap();
    assert_eq!(s.line("playerlines 2 1").unwrap().trim(), "second");
    assert!(!s.line("suggest").unwrap().contains("playerlines"));
    assert!(s.line("accept 1 duplicate").is_err());
    assert!(
        !fs::read_to_string(dir.join(".supertoken.toml"))
            .unwrap()
            .contains("playerlines")
    );
    s.line("stats reset").unwrap();
    let body = "This is a repeated test phrase with  spaces.";
    for _ in 0..2 {
        assert_eq!(s.line(&format!("expand {body}")).unwrap(), body);
    }
    assert!(s.line("suggest").unwrap().contains("accept 2 NAME"));
    s.line("accept 2 phrase").unwrap();
    s.line("stats reset").unwrap();
    assert_eq!(s.line("phrase").unwrap(), body);
    assert!(s.line("stats").unwrap().contains("~0 input tokens saved"));
    s.line("suggest off").unwrap();
    s.line("batch\nexpand another repeated phrase\nexpand another repeated phrase")
        .unwrap();
    assert!(s.line("stats").unwrap().contains("3 requests"));
    assert!(!s.line("suggest").unwrap().contains("accept"));
    assert!(
        !Session::open_with_dictionary(dir, None)
            .unwrap()
            .line("stats")
            .unwrap()
            .contains("3 requests")
    );
}

#[test]
fn bind_then_batch_cli() {
    let root = fixture();
    let dir = root.path();
    let dict = dir.join("user.toml");
    let run = |args: &[&str]| cli_with_dictionary(dir, args, &dict);
    fs::write(dir.join("Player.cs"), "one\ntwo\n").unwrap();
    assert_eq!(
        ok(run(&[
            "bind", "global", "lines", "read", "player", "--", "2", "1"
        ])),
        "two\n"
    );
    assert_eq!(
        ok(run(&["batch", "lines 1 1", "lines 2 1"])),
        "[1 lines]\none\n[2 lines]\ntwo\n"
    );
    assert!(!run(&["bind", "bad", "read", "player"]).status.success());
    assert!(
        !run(&["bind", "project", "bad", "read", "missing.txt"])
            .status
            .success()
    );
    assert!(!run(&["preview", "bad"]).status.success());
    assert!(!run(&["batch", "global text bad hi"]).status.success());
    assert!(!run(&["batch", "write out.cs record Item"]).status.success());
    assert!(!dir.join("out.cs").exists());
    fs::write(dir.join("Player.cs"), "💡".repeat(17000)).unwrap();
    assert!(!run(&["batch", "lines 1 1"]).status.success());
}

#[test]
fn scoped_cli_definitions_persist_without_overwriting() {
    let repo = fixture();
    let other = tempdir().unwrap();
    let dictionary = other.path().join("settings/dictionary.toml");
    let run = |args: &[&str]| cli_with_dictionary(repo.path(), args, &dictionary);
    ok(run(&["global", "aliases", "history", "log", "3"]));
    ok(run(&["project", "aliases", "history", "log", "1"]));
    assert!(ok(run(&["list", "aliases"])).contains("history log 1"));
    assert!(
        ok(cli_with_dictionary(
            other.path(),
            &["list", "aliases"],
            &dictionary
        ))
        .contains("history log 3")
    );
    assert!(!run(&["session", "text", "x", "y"]).status.success());
    assert!(
        !run(&["project", "aliases", "history", "log", "2"])
            .status
            .success()
    );
    assert!(
        !run(&["global", "aliases", "bad", "git", "push"])
            .status
            .success()
    );
    assert_eq!(ok(run(&["notice"])), "exact  text\n");
    assert!(
        !cli(repo.path(), &["global", "text", "disabled", "no"])
            .status
            .success()
    );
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
        assert!(
            Session::open_with_dictionary(dir.path(), None).is_err(),
            "{config}"
        );
    }
}

#[test]
fn common_file_queries_work_without_powershell() {
    let root = fixture();
    let dir = root.path();
    let query = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_st"))
            .current_dir(dir)
            .env("SUPERTOKEN_DICTIONARY", "")
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
    };
    fs::write(dir.join("World Map.cs"), "\u{feff}FIRST\r\n\r\nlast").unwrap();
    assert_eq!(query(&["read", "world", "1", "2"]), "FIRST\n\n");
    assert_eq!(query(&["read", "world", "4", "1"]), "");
    assert_eq!(query(&["tail", "world", "2"]), "\nlast\n");
    assert_eq!(query(&["match", "world", "first"]), "1: FIRST\n");
    fs::write(dir.join("World Map.cs"), "Δ\n世界\n").unwrap();
    assert_eq!(query(&["tail", "world", "1"]), "世界\n");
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

#[cfg(target_os = "linux")]
#[test]
fn linux_file_queries_stream_utf8_and_include_hidden_names() {
    let root = fixture();
    let dir = root.path();
    let files = dir.join("data");
    fs::create_dir(&files).unwrap();
    fs::write(files.join(".hidden"), "").unwrap();
    let contents = format!("\u{feff}Été\r\n{}\nFin\n", "x".repeat(8 * 1024 * 1024));
    fs::write(files.join("log"), contents).unwrap();
    let query = |args: &[&str]| {
        ok(Command::new(env!("CARGO_BIN_EXE_st"))
            .current_dir(dir)
            .env("SUPERTOKEN_DICTIONARY", "")
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap())
    };
    assert_eq!(query(&["files", "./data"]), ".hidden\nlog\n");
    assert_eq!(query(&["read", "data/log", "1", "1"]), "Été\n");
    assert_eq!(query(&["match", "data/log", "ÉTÉ"]), "1: Été\n");
    assert_eq!(query(&["tail", "data/log", "1"]), "Fin\n");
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
    fs::write(dir.join(".gitignore"), "private.tmp\n").unwrap();
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("packs/global.toml");
    let global = |args: &[&str]| ok(cli_with_dictionary(dir, args, &pack));
    for (words, native) in [
        ("last", "log --oneline -n 1"),
        ("recent", "log --oneline -n 5"),
        ("tracked", "ls-files"),
        ("remotes", "remote"),
        ("reporoot", "rev-parse --show-toplevel"),
        ("ignored private.tmp", "check-ignore -v -- private.tmp"),
        ("indexstat", "diff --cached --stat"),
        ("indexcheck", "diff --cached --check"),
        ("indexfind edited", "grep --cached -IilF -e edited -- ."),
        ("mainfiles", "diff --name-only main...HEAD"),
        ("mainstat", "diff --stat main...HEAD"),
        ("maindiff", "diff main...HEAD"),
    ] {
        let native: Vec<_> = native.split_whitespace().collect();
        assert_eq!(
            global(&words.split_whitespace().collect::<Vec<_>>()),
            git(&native),
            "{words}"
        );
    }
    assert_eq!(
        global(&["indexstat", "world"]),
        git(&["diff", "--cached", "--stat", "--", "World Map.cs"])
    );
    assert_eq!(global(&["indexfind", "no_such_string_123"]), "");
    git(&["commit", "-m", "next"]);
    assert_eq!(ok(cli(dir, &["changed", "dev", "world"])), "World Map.cs\n");
    assert_eq!(cli(dir, &["diff", "missing"]).status.code(), Some(128));
}

#[test]
fn literal_slots_and_exact_search_patterns() {
    let root = fixture();
    fs::write(root.path().join("Player.cs"), "one  two\nfn resolve\n").unwrap();
    let mut s = Session::open_with_dictionary(root.path(), None).unwrap();
    s.line("session text term one  two").unwrap();
    s.line("session text outer {term} $(echo hi)").unwrap();
    for q in [
        "match player one  two",
        r#"match player "one  two""#,
        "fill match player {term}",
        "bind lines match player -- one  two",
        "lines one  two",
    ] {
        assert_eq!(
            s.line(q).unwrap().lines().next().unwrap(),
            "1: one  two",
            "{q}"
        );
    }
    assert!(
        s.line("batch\nmatch player one  two\nlines \"fn resolve\"")
            .unwrap()
            .contains("2: fn resolve")
    );
    assert_eq!(
        s.line(r#"$"echo {outer} / {player} {{x}}""#).unwrap(),
        "echo {term} $(echo hi) / Player.cs {x}"
    );
    assert_eq!(s.line("fmt {model User}").unwrap(), "class User {}\n");
    for q in [
        "fmt {status}",
        "fmt {lines}",
        "fmt {unknown}",
        "fmt {",
        "fmt }",
        "fmt {}",
    ] {
        assert!(s.line(q).is_err(), "{q}");
    }
    s.line("capture first read player 1 1").unwrap();
    assert_eq!(
        s.line("fill match player @first")
            .unwrap()
            .lines()
            .next()
            .unwrap(),
        "1: one  two"
    );
}

#[test]
fn exact_raw_limits_precede_alias_creation_and_crlf_roundtrips() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join(".supertoken.toml"), "[text]\r\n").unwrap();
    fs::write(dir.path().join("large.txt"), vec![b'a'; 70000]).unwrap();
    let mut s = Session::open_with_dictionary(dir.path(), None).unwrap();
    assert!(s.line("bind project big raw large.txt").is_err());
    assert!(s.line("preview big").is_err());
    s.line("project text label first\r\nsecond\nthird").unwrap();
    assert_eq!(s.line("label").unwrap(), "first\r\nsecond\nthird");
}

#[cfg(windows)]
#[test]
fn windows_legacy_utf8_fallback() {
    let dir = tempdir().unwrap();
    let line = "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}";
    fs::write(
        dir.path().join("utf.txt"),
        format!("{line}\n{}{line}\n", "x\n".repeat(4 * 1024 * 1024)),
    )
    .unwrap();
    for args in [
        vec!["read", "utf.txt", "1", "1"],
        vec!["tail", "utf.txt", "1"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_st"))
            .env("SUPERTOKEN_DICTIONARY", "")
            .current_dir(dir.path())
            .env(
                "PATH",
                Path::new(&std::env::var_os("WINDIR").unwrap())
                    .join("System32/WindowsPowerShell/v1.0"),
            )
            .args(args)
            .output()
            .unwrap();
        assert_eq!(ok(out).trim(), line);
    }
}

#[cfg(windows)]
#[test]
fn rejects_junction_outside_workspace() {
    let root = tempdir().unwrap();
    let other = tempdir().unwrap();
    fs::write(other.path().join("outside.txt"), "outside").unwrap();
    let output=Command::new("pwsh").env("TEST_FROM",root.path().join("link")).env("TEST_TO",other.path())
        .args(["-NoProfile","-Command","New-Item -ItemType Junction -Path $env:TEST_FROM -Target $env:TEST_TO -ErrorAction Stop"]).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for args in [
        vec!["raw", "link/outside.txt"],
        vec!["read", "link/outside.txt"],
        vec!["write", "link/new.txt", "struct", "Test"],
    ] {
        assert!(!cli(root.path(), &args).status.success());
    }
    assert!(!other.path().join("new.txt").exists());
}

#[test]
fn hints_need_enough_reuse_to_cover_setup() {
    let dir = tempdir().unwrap();
    let mut s = Session::open_with_dictionary(dir.path(), None).unwrap();
    let path = format!("{}.txt", "very_long_repeated_project_path_".repeat(4));
    fs::write(dir.path().join(&path), "hello").unwrap();
    let query = format!("read {path} 1 1");
    assert!(!s.line(&query).unwrap().contains("hint"));
    assert!(!s.line(&query).unwrap().contains("hint"));
    let tip = s.line(&query).unwrap();
    assert!(
        tip.contains(&format!("bind verylongre read {path} -- 1 1")),
        "{tip}"
    );
    assert!(!s.line(&query).unwrap().contains("hint"));
}

#[test]
fn implicit_words_are_single_pass_and_never_resolve_commands() {
    let root = fixture();
    let mut s = Session::open_with_dictionary(root.path(), None).unwrap();
    s.line("session text base origin/main").unwrap();
    s.line("session text server src/game").unwrap();
    s.line("session text myString server {base} $(throw 2)")
        .unwrap();
    s.line("session boilerplate fixed pub struct T;").unwrap();
    assert_eq!(
        s.line("inter git diff base -- server/player").unwrap(),
        "git diff origin/main -- src/game/Player.cs"
    );
    assert_eq!(
        s.line("inter echo  myString!\t@server @@ @missing")
            .unwrap(),
        "echo  server {base} $(throw 2)!\tserver @ @missing"
    );
    assert_eq!(
        s.line("inter serverless SERVER x_server server9 3server \u{3b2}server")
            .unwrap(),
        "serverless SERVER x_server server9 3server \u{3b2}server"
    );
    assert_eq!(
        s.line("inter status newfiles model User fixed").unwrap(),
        "status newfiles model User pub struct T;"
    );
    assert_eq!(
        s.line("inter {server}\n    server").unwrap(),
        "{src/game}\n    src/game"
    );
    assert_eq!(
        s.line("fmt server {server} {model User}").unwrap(),
        "server src/game class User {}\n"
    );
    assert_eq!(
        s.display("inter server/player").unwrap(),
        "src/game/Player.cs"
    );
    s.line("capture saved inter base  server").unwrap();
    assert_eq!(s.line("inter saved").unwrap(), "origin/main  src/game");
    let batch = s.line("batch\ninter echo  server\nfmt {player}").unwrap();
    assert!(batch.contains("echo  src/game") && batch.contains("Player.cs"));
    s.line("leave paths").unwrap();
    assert_eq!(s.line("inter player server").unwrap(), "player src/game");
    assert!(s.line("session text inter invalid").is_err());
    let large = "x".repeat(4096);
    s.line(&format!("session text huge {large}")).unwrap();
    assert!(s.line(&format!("inter {}", "huge ".repeat(257))).is_err());
    assert_eq!(
        ok(cli(root.path(), &["inter", "file: player"])),
        "file: Player.cs"
    );
}

#[test]
fn shared_report_example_matches_the_readme() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/test-report");
    let mut s = Session::open_with_dictionary(&dir, None).unwrap();
    assert_eq!(s.line("totals").unwrap().trim(), "3 passed, 0 failed");
    let head = s.line("firsttwo").unwrap();
    let body = s.line("raw report").unwrap();
    // Raw preserves file endings, range reads use platform endings.
    assert!(head.lines().eq(body.lines().take(2)));
    assert_eq!(head.lines().count(), 2);
    let link = "See [Checkout integration tests](artifacts/windows-x64/integration/checkout/summary.txt) on Windows Server 2025 (x64).";
    assert_eq!(
        s.line("inter See [suite](report) on runner.").unwrap(),
        link
    );
    assert_eq!(
        s.line("fmt See [{suite}]({report}) on {runner}.").unwrap(),
        link
    );
}
