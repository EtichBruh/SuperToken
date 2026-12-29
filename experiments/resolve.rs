//! Standalone timing experiment for the 12 cases in variants.py.
//! Compile with rustc --edition 2021 -O. No process execution or I/O in resolve.

use std::collections::BTreeMap;
use std::hint::black_box;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

struct Project {
    root: String,
    paths: BTreeMap<String, String>,
}

struct Groups {
    git: bool,
    server: Option<Project>,
}

#[derive(Debug, PartialEq, Eq)]
struct Plan {
    cwd: String,
    program: String,
    args: Vec<String>,
}

// Only the fixture's approved verbs, refs and project paths are accepted.
fn resolve(groups: &Groups, line: &str) -> Result<Plan, &'static str> {
    if !groups.git {
        return Err("inactive git group");
    }
    let project = groups.server.as_ref().ok_or("inactive project")?;
    let mut words = line.split(' ');
    let flag = match words.next() {
        Some("changed") => Some("--name-only"),
        Some("stat") => Some("--stat"),
        Some("diff") => None,
        _ => return Err("unknown verb"),
    };
    let branch = match words.next() {
        Some(name @ ("main" | "dev")) => name,
        _ => return Err("unknown ref"),
    };
    let name = words.next().ok_or("missing path")?;
    let path = project.paths.get(name).ok_or("unknown path")?;
    if words.next().is_some() {
        return Err("extra argument");
    }

    let mut args = Vec::with_capacity(5);
    args.push("diff".into());
    if let Some(flag) = flag {
        args.push(flag.into());
    }
    args.push(format!("{branch}...HEAD"));
    args.push("--".into());
    args.push(path.clone());
    Ok(Plan {
        cwd: project.root.clone(),
        program: "git".into(),
        args,
    })
}

fn fixture(path_count: usize) -> Groups {
    let mut paths = BTreeMap::new();
    paths.insert("player".into(), "Game/Entities/Player/Player.cs".into());
    paths.insert("world".into(), "Game/Entities/World/World.cs".into());
    for i in 2..path_count {
        paths.insert(format!("path{i}"), format!("Game/Generated/{i}.cs"));
    }
    Groups {
        git: true,
        server: Some(Project {
            root: "AnomRealms-Server".into(),
            paths,
        }),
    }
}

fn check(groups: &mut Groups) -> Vec<String> {
    let mut inputs = Vec::new();
    for (verb, option) in [
        ("changed", "--name-only "),
        ("stat", "--stat "),
        ("diff", ""),
    ] {
        for branch in ["main", "dev"] {
            for (name, class) in [("player", "Player"), ("world", "World")] {
                let line = format!("{verb} {branch} {name}");
                let plan = resolve(groups, &line).unwrap();
                let expected =
                    format!("diff {option}{branch}...HEAD -- Game/Entities/{class}/{class}.cs");
                assert_eq!(plan.program, "git");
                assert_eq!(plan.cwd, "AnomRealms-Server");
                assert_eq!(plan.args, expected.split(' ').collect::<Vec<_>>());
                inputs.push(line);
            }
        }
    }
    for invalid in [
        "diff",
        "diff main",
        "show dev player",
        "stat dev missing",
        "stat unknown world",
        "changed main player extra",
    ] {
        assert!(resolve(groups, invalid).is_err());
    }
    let project = groups.server.take();
    assert_eq!(resolve(groups, &inputs[0]), Err("inactive project"));
    groups.server = project;
    groups.git = false;
    assert_eq!(resolve(groups, &inputs[0]), Err("inactive git group"));
    groups.git = true;
    inputs
}

// The only executable this test starts is a copy of itself. Each child
// formats a dry-run plan, never invoking Git, PowerShell or a model.
fn worker() -> io::Result<()> {
    let groups = fixture(2);
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        writeln!(out, "{:?}", resolve(&groups, &line?))?;
        out.flush()?;
    }
    Ok(())
}

fn time_transport() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut groups = fixture(2);
    let inputs = check(&mut groups);
    let expected: Vec<_> = inputs
        .iter()
        .map(|s| format!("{:?}", resolve(&groups, s)))
        .collect();
    // Same request and response bytes, either one helper per call or one per session.
    for (children, calls) in [(1, 1200), (60, 1)] {
        let mut times = Vec::new();
        for i in 0..children {
            let launch = Instant::now();
            let mut child = Command::new(&exe)
                .arg("--worker")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let mut send = child.stdin.take().unwrap();
            let mut recv = BufReader::new(child.stdout.take().unwrap());
            let mut response = String::new();
            for j in 0..calls {
                let index = (i + j) % inputs.len();
                response.clear();
                let start = Instant::now();
                writeln!(send, "{}", inputs[index])?;
                send.flush()?;
                recv.read_line(&mut response)?;
                let elapsed = start.elapsed();
                assert_eq!(response.trim_end(), expected[index]);
                if j >= 12 {
                    times.push(elapsed);
                }
            }
            drop(send);
            assert!(child.wait()?.success());
            if calls == 1 {
                times.push(launch.elapsed());
            }
        }
        times.sort_unstable();
        let mode = if calls == 1 {
            "launch + request + exit"
        } else {
            "warm pipe round trip"
        };
        let n = times.len();
        println!(
            "{mode} | {n} calls | p50 {:?} p95 {:?}",
            times[n / 2 - 1],
            times[(95 * n).div_ceil(100) - 1]
        );
    }
    Ok(())
}

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--worker") {
        return worker();
    }
    for size in [2, 10_000] {
        let mut groups = fixture(size);
        let inputs = check(&mut groups);
        let batch = || {
            for _ in 0..100 {
                for line in &inputs {
                    black_box(resolve(black_box(&groups), black_box(line)).unwrap());
                }
            }
        };
        for _ in 0..10 {
            batch();
        }
        let mut samples = Vec::new();
        for _ in 0..200 {
            let start = Instant::now();
            batch();
            samples.push(start.elapsed().as_nanos() / (inputs.len() as u128 * 100));
        }
        samples.sort_unstable();
        println!(
            "{size} paths | checks passed | ns/request, batch means: p50 {} p95 {}",
            samples[99], samples[189]
        );
    }
    time_transport()
}
