use crate::{Plan::*, Result, Session};
use std::path::{Component, Path};
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq, Clone)]
pub enum Plan {
    Info(String),
    Snippet(String),
    Raw(String),
    Summary(String, u32),
    Regex {
        path: String,
        pattern: String,
        group: Option<usize>,
        context: usize,
    },
    Git(Vec<String>),
    Pwsh {
        script: &'static str,
        path: String,
        data: String,
        count: u32,
    },
}

impl Plan {
    // Approximate what a person would type, excluding transport and safety flags.
    // These strings are for measurement only and never sent to a shell.
    pub(crate) fn baseline(&self) -> Option<usize> {
        Some(match self {
            Info(_) | Snippet(_) | Summary(..) => return None,
            Regex {
                path,
                pattern,
                group,
                context,
            } => {
                let opts = match group {
                    Some(0) => "-o ".into(),
                    Some(n) => format!("-o -r '${n}' "),
                    None if *context > 0 => format!("-n -C{context} "),
                    None => "-n ".into(),
                };
                format!("rg {opts}'{pattern}' '{path}'").len()
            }
            Raw(path) if cfg!(target_os = "linux") => format!("cat '{path}'").len(),
            Raw(path) => format!("gc -Raw '{path}'").len(),
            Git(args) if args.first().is_some_and(|s| s == "status") => "git status -sb".len(),
            Git(args) => {
                // A trailing path separator with no paths is optional.
                let end = args.len() - usize::from(args.last().is_some_and(|s| s == "--"));
                3 + args[..end]
                    .iter()
                    .filter(|s| !matches!(s.as_str(), "--no-ext-diff" | "--no-textconv"))
                    .map(|s| 1 + s.len())
                    .sum::<usize>()
            }
            Pwsh {
                script,
                path,
                data,
                count,
            } => match *script {
                FILES if cfg!(target_os = "linux") => format!("ls -A '{path}'"),
                MATCH if cfg!(target_os = "linux") => format!("rg -inF '{data}' '{path}'"),
                TAIL if cfg!(target_os = "linux") => format!("tail -n {count} '{path}'"),
                READ if cfg!(target_os = "linux") => {
                    let first = data.parse::<u32>().unwrap_or(1);
                    if first == 1 {
                        format!("head -n {count} '{path}'")
                    } else {
                        format!(
                            "sed -n '{first},{}p' '{path}'",
                            first.saturating_add(*count).saturating_sub(1)
                        )
                    }
                }
                FILES => format!("ls '{path}' -Force -Name"),
                MATCH => {
                    format!("sls -SimpleMatch '{data}' '{path}'")
                }
                TAIL => format!("gc '{path}' -Tail {count}"),
                _ => format!(
                    "gc '{path}' | select -Skip {} -First {count}",
                    data.parse::<u32>().unwrap_or(1).saturating_sub(1)
                ),
            }
            .len(),
        })
    }

    pub(crate) fn is_read(&self) -> bool {
        matches!(
            self,
            Raw(_)
                | Regex { .. }
                | Pwsh {
                    script: READ | TAIL | MATCH,
                    ..
                }
        )
    }

    pub fn preview(&self) -> String {
        match self {
            Info(value) | Snippet(value) => value.clone(),
            Regex {
                path,
                pattern,
                group,
                context,
            } => format!("rx {path:?} pattern={pattern:?} group={group:?} context={context}"),
            Summary(path, count) => format!("summary {path:?} {count}"),
            Raw(path) => format!("raw {path:?}"),
            Git(args) => format!("git {args:?}"),
            Pwsh {
                script,
                path,
                data,
                count,
            } if cfg!(target_os = "linux") => match *script {
                FILES => format!("files {path:?}"),
                READ => format!("read {path:?} {data} {count}"),
                TAIL => format!("tail {path:?} {count}"),
                _ => format!("match {path:?} {data:?}"),
            },
            Pwsh {
                script,
                path,
                data,
                count,
            } => format!("pwsh path={path:?} data={data:?} count={count}\n{script}"),
        }
    }
}

pub(crate) fn relative(path: &str) -> Result<()> {
    if path.is_empty()
        || path.contains([':', '\0', '\n', '\r'])
        || Path::new(path)
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err("use a workspace-relative path without parent traversal".into());
    }
    Ok(())
}

pub fn checked_file(root: &Path, path: &str) -> Result<std::path::PathBuf> {
    relative(path)?;
    let full = root.join(path);
    let canonical = full.canonicalize().map_err(|e| format!("{path}: {e}"))?;
    if !canonical.starts_with(root) {
        return Err("path leaves workspace".into());
    }
    Ok(canonical)
}

pub(crate) fn path_arg(session: &Session, token: &str) -> Result<String> {
    session.vocab.check_conflict(token)?;
    if let Some(path) = session.vocab.paths.get(token) {
        session.enabled("paths")?;
        return Ok(path.clone());
    }
    if crate::identifier(token) {
        return Err(format!(
            "unknown path word {token}. Use ./{token} for a literal"
        ));
    }
    relative(token)?;
    Ok(token.into())
}

fn number(arg: Option<&&str>, default: u32, limit: u32) -> Result<u32> {
    match arg {
        None => Ok(default),
        Some(s) => s
            .parse()
            .ok()
            .filter(|n| (1..=limit).contains(n))
            .ok_or_else(|| format!("expected an integer in 1..={limit}")),
    }
}

// Request values travel only in environment variables, never in the script text.
pub(crate) const READ: &str = "Get-Content -LiteralPath $env:ST_PATH | Select-Object -Skip ([int]$env:ST_DATA - 1) -First ([int]$env:ST_COUNT)";
pub(crate) const TAIL: &str = "Get-Content -LiteralPath $env:ST_PATH -Tail ([int]$env:ST_COUNT)";
const FILES: &str = "Get-ChildItem -LiteralPath $env:ST_PATH -Force | Sort-Object Name | Select-Object -ExpandProperty Name";
const MATCH: &str = "Select-String -LiteralPath $env:ST_PATH -SimpleMatch -Pattern $env:ST_DATA | Select-Object -First 100 | ForEach-Object { '{0}: {1}' -f $_.LineNumber, $_.Line }";

pub(crate) fn operation(session: &Session, verb: &str, args: &[&str]) -> Result<Plan> {
    let bad = || format!("invalid arguments for {verb}. Try find {verb}");
    let target = |s: &str| path_arg(session, s);
    let git = |v: Vec<&str>| Git(v.into_iter().map(str::to_owned).collect());
    let pwsh = |script, path, data, count| Pwsh {
        script,
        path,
        data,
        count,
    };
    match verb {
        "status" if args.is_empty() => Ok(git(vec!["status", "--short", "--branch"])),
        "inspect" => match args {
            ["root"] => Ok(git(vec!["rev-parse", "--show-toplevel"])),
            ["remotes"] => Ok(git(vec!["remote"])),
            ["files"] => Ok(git(vec!["ls-files"])),
            [mode @ ("check" | "stat"), rest @ ..] if rest.len() <= 1 => {
                let mut v = vec![
                    "diff".into(),
                    "--no-ext-diff".into(),
                    "--no-textconv".into(),
                    "--cached".into(),
                    format!("--{mode}"),
                    "--".into(),
                ];
                if let [path] = rest {
                    v.push(target(path)?);
                }
                Ok(Git(v))
            }
            ["ignored", paths @ ..] if !paths.is_empty() => {
                let mut v = vec!["check-ignore".into(), "-v".into(), "--".into()];
                for path in paths {
                    v.push(target(path)?);
                }
                Ok(Git(v))
            }
            ["grep", terms @ ..] if !terms.is_empty() => Ok(git(vec![
                "grep",
                "--cached",
                "-IilF",
                "-e",
                &terms.join(" "),
                "--",
                ".",
            ])),
            _ => Err(bad()),
        },
        "log" if args.len() <= 1 => Ok(git(vec![
            "log",
            "--oneline",
            "-n",
            &number(args.first(), 10, 500)?.to_string(),
        ])),
        "changed" | "diff" | "stat" | "work" | "staged" => {
            let mut v = vec![
                "diff".to_string(),
                "--no-ext-diff".into(),
                "--no-textconv".into(),
            ];
            let rest = match verb {
                "work" => args,
                "staged" => {
                    v.push("--cached".into());
                    args
                }
                _ => {
                    let (&branch, rest) = args.split_first().ok_or_else(bad)?;
                    if branch.is_empty()
                        || branch.starts_with('-')
                        || branch.contains("..")
                        || !branch
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"/_-.".contains(&c))
                    {
                        return Err("expected a simple branch, tag or commit".into());
                    }
                    match verb {
                        "changed" => v.push("--name-only".into()),
                        "stat" => v.push("--stat".into()),
                        _ => (),
                    }
                    v.push(format!("{branch}...HEAD"));
                    rest
                }
            };
            v.push("--".into());
            match rest {
                [] => (),
                [p] => v.push(target(p)?),
                _ => return Err(bad()),
            }
            Ok(Git(v))
        }
        "files" if args.len() <= 1 => Ok(pwsh(
            FILES,
            target(args.first().copied().unwrap_or("."))?,
            String::new(),
            0,
        )),
        "rx" => crate::search::query(session, args),
        "summary" if (1..=2).contains(&args.len()) => {
            Ok(Summary(target(args[0])?, number(args.get(1), 12, 100)?))
        }
        "raw" if args.len() == 1 => Ok(Raw(target(args[0])?)),
        "read" if (1..=3).contains(&args.len()) => Ok(pwsh(
            READ,
            target(args[0])?,
            number(args.get(1), 1, 100_000_000)?.to_string(),
            number(args.get(2), 40, 2000)?,
        )),
        "tail" if (1..=2).contains(&args.len()) => Ok(pwsh(
            TAIL,
            target(args[0])?,
            String::new(),
            number(args.get(1), 20, 2000)?,
        )),
        "match" if args.len() >= 2 => {
            let pattern = args[1..].join(" ");
            let pattern = pattern
                .strip_suffix("\r\n")
                .or_else(|| pattern.strip_suffix('\n'))
                .unwrap_or(&pattern);
            if pattern.is_empty() || pattern.contains(['\r', '\n']) {
                return Err("match needs a single nonempty line".into());
            }
            Ok(pwsh(MATCH, target(args[0])?, pattern.to_owned(), 100))
        }
        _ => Err(bad()),
    }
}

pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

// Linux has no cmdlet dependency. Stop after the requested range or matches,
// and retain only the last requested lines for a tail.
#[cfg(target_os = "linux")]
fn linux_query(path: &Path, script: &str, data: &str, count: u32) -> std::io::Result<String> {
    use std::collections::VecDeque;
    use std::fmt::Write;
    use std::io::{BufRead, BufReader};

    let mut out = String::new();
    if script == FILES {
        let mut names = if path.is_dir() {
            std::fs::read_dir(path)?
                .map(|entry| entry.map(|e| e.file_name()))
                .collect::<std::io::Result<Vec<_>>>()?
        } else {
            vec![path.file_name().unwrap_or_default().to_owned()]
        };
        names.sort_unstable();
        for name in names {
            writeln!(out, "{}", name.to_string_lossy()).unwrap();
        }
        return Ok(out);
    }

    let count = count as usize;
    let lines = BufReader::new(std::fs::File::open(path)?)
        .lines()
        .enumerate();
    let mut tail = VecDeque::new();
    let first = data.parse::<usize>().unwrap_or(1);
    let needle = data.to_lowercase();
    let mut emitted = 0;
    for (i, line) in lines {
        let mut line = line?;
        if i == 0 && line.starts_with('\u{feff}') {
            line.drain(..3);
        }
        match script {
            READ if i + 1 < first => continue,
            READ => writeln!(out, "{line}").unwrap(),
            MATCH if !line.to_lowercase().contains(&needle) => continue,
            MATCH => writeln!(out, "{}: {line}", i + 1).unwrap(),
            TAIL => {
                if tail.len() == count {
                    tail.pop_front();
                }
                tail.push_back(line);
                continue;
            }
            _ => return Err(std::io::Error::other("unknown file query")),
        }
        emitted += 1;
        if emitted >= count {
            break;
        }
    }
    for line in tail {
        writeln!(out, "{line}").unwrap();
    }
    Ok(out)
}

// Avoid a nested PowerShell process for ordinary source files. Keep the original
// cmdlets for directory collation, non-UTF-8 encodings and large inputs.
#[cfg(not(target_os = "linux"))]
fn native_lines(path: &Path, script: &str, data: &str, count: u32) -> Option<Output> {
    if script == FILES || path.metadata().ok()?.len() > 8 * 1024 * 1024 {
        return None;
    }
    let input = std::fs::read_to_string(path).ok()?;
    let input = input.strip_prefix('\u{feff}').unwrap_or(&input);
    if input.contains('\0')
        || input
            .as_bytes()
            .windows(2)
            .any(|s| s[0] == b'\r' && s[1] != b'\n')
        || input.ends_with('\r')
    {
        return None;
    }
    let mut stdout = String::new();
    let mut append = |line: &str| {
        stdout.push_str(line);
        stdout.push_str(if cfg!(windows) { "\r\n" } else { "\n" });
    };
    let count = count as usize;
    match script {
        READ => input
            .lines()
            .skip(data.parse::<usize>().ok()?.checked_sub(1)?)
            .take(count)
            .for_each(append),
        TAIL => input
            .lines()
            .skip(input.lines().count().saturating_sub(count))
            .for_each(append),
        MATCH if data.is_ascii() && input.is_ascii() => {
            let needle = data.to_ascii_lowercase();
            for (i, line) in input
                .lines()
                .enumerate()
                .filter(|(_, line)| line.to_ascii_lowercase().contains(&needle))
                .take(count)
            {
                append(&format!("{}: {line}", i + 1));
            }
        }
        _ => return None,
    }
    Some(Output {
        stdout,
        stderr: String::new(),
        code: 0,
    })
}

// Drain both pipes concurrently. A hung child must not own a session forever.
fn child_output(
    cmd: &mut Command,
    limit: std::time::Duration,
) -> std::io::Result<std::process::Output> {
    use std::{
        io::{self, Read},
        thread,
        time::{Duration, Instant},
    };
    fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<io::Result<Vec<u8>>> {
        thread::spawn(move || {
            let mut data = Vec::new();
            pipe.read_to_end(&mut data)?;
            Ok(data)
        })
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = drain(child.stdout.take().unwrap());
    let stderr = drain(child.stderr.take().unwrap());
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()?
            && stdout.is_finished()
            && stderr.is_finished()
        {
            return Ok(std::process::Output {
                status,
                stdout: stdout
                    .join()
                    .map_err(|_| io::Error::other("stdout reader failed"))??,
                stderr: stderr
                    .join()
                    .map_err(|_| io::Error::other("stderr reader failed"))??,
            });
        }
        if start.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("child process exceeded {limit:?}"),
            ));
        }
        thread::sleep(Duration::from_millis(2));
    }
}

pub fn run(root: &Path, plan: Plan) -> Result<Output> {
    let grep = matches!(&plan,Git(args) if args.first().is_some_and(|s|s=="grep"));
    let mut child = match plan {
        Regex {
            path,
            pattern,
            group,
            context,
        } => {
            let full = checked_file(root, &path)?;
            return Ok(Output {
                stdout: crate::search::search(&full, &pattern, group, context)?,
                stderr: String::new(),
                code: 0,
            });
        }
        Summary(path, count) => {
            let full = checked_file(root, &path)?;
            return Ok(Output {
                stdout: crate::compact::summary(&full, count as usize)?,
                stderr: String::new(),
                code: 0,
            });
        }
        Raw(path) => {
            let full = checked_file(root, &path)?;
            if !full.is_file() {
                return Err("expected a regular file".into());
            }
            let mut stdout = std::fs::read_to_string(full).map_err(|e| format!("{path}: {e}"))?;
            if stdout.starts_with('\u{feff}') {
                stdout.drain(..3);
            }
            return Ok(Output {
                stdout,
                stderr: String::new(),
                code: 0,
            });
        }
        Info(mut value) => {
            if !value.ends_with('\n') {
                value.push('\n');
            }
            return Ok(Output {
                stdout: value,
                stderr: String::new(),
                code: 0,
            });
        }
        Snippet(value) => {
            return Ok(Output {
                stdout: value,
                stderr: String::new(),
                code: 0,
            });
        }
        Git(args) => {
            if !root.join(".git").exists() {
                return Err("no Git checkout at workspace root. Set --root to a repository".into());
            }
            let mut cmd = Command::new("git");
            for (key, _) in std::env::vars_os() {
                if key
                    .to_string_lossy()
                    .to_ascii_uppercase()
                    .starts_with("GIT_")
                {
                    cmd.env_remove(key);
                }
            }
            // The Windows sandbox grants trust via protected command-scope config.
            // Re-create only an explicit grant for this exact canonical root. A
            // later empty entry resets earlier grants, just like Git itself.
            let mut trusted = false;
            let count = std::env::var("GIT_CONFIG_COUNT")
                .ok()
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or_default();
            if count <= 1024 {
                for i in 0..count {
                    if std::env::var(format!("GIT_CONFIG_KEY_{i}"))
                        .is_ok_and(|k| k.eq_ignore_ascii_case("safe.directory"))
                        && let Some(v) = std::env::var_os(format!("GIT_CONFIG_VALUE_{i}"))
                    {
                        if v.is_empty() {
                            trusted = false;
                        } else if Path::new(&v).is_absolute()
                            && Path::new(&v).canonicalize().is_ok_and(|p| p == root)
                        {
                            trusted = true;
                        }
                    }
                }
            }
            if trusted {
                let display = root.to_string_lossy();
                let path = display.strip_prefix(r"\\?\").unwrap_or(&display);
                cmd.arg("-c").arg(format!(
                    "safe.directory={}",
                    if cfg!(windows) {
                        path.replace('\\', "/")
                    } else {
                        path.to_owned()
                    }
                ));
            }
            cmd.args(["-c", "core.quotePath=false"]);
            // check-ignore rejects literal pathspec magic and already takes filenames.
            if args.first().is_none_or(|arg| arg != "check-ignore") {
                cmd.arg("--literal-pathspecs");
            }
            cmd.args([
                "--no-pager",
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
            ])
            .args(args);
            cmd
        }
        Pwsh {
            script,
            path,
            data,
            count,
        } => {
            let full = checked_file(root, &path)?;
            if script != FILES && !full.is_file() {
                return Err("expected a regular file".into());
            }
            #[cfg(target_os = "linux")]
            return Ok(Output {
                stdout: linux_query(&full, script, &data, count)
                    .map_err(|e| format!("{path}: {e}"))?,
                stderr: String::new(),
                code: 0,
            });
            #[cfg(not(target_os = "linux"))]
            {
                if let Some(output) = native_lines(&full, script, &data, count) {
                    return Ok(output);
                }
                let mut cmd = Command::new("pwsh");
                cmd.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
                    .arg(format!("$ErrorActionPreference='Stop'; {script}"))
                    .env("ST_PATH", full)
                    .env("ST_DATA", data)
                    .env("ST_COUNT", count.to_string());
                cmd
            }
        }
    };
    let name = child.get_program().to_string_lossy().into_owned();
    let limit = std::time::Duration::from_secs(30);
    let mut result = child_output(child.current_dir(root), limit);
    // PowerShell 7 is optional on Windows. The fixed scripts also run in 5.1.
    if cfg!(windows)
        && name == "pwsh"
        && matches!(&result, Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        let mut old = Command::new("powershell");
        for arg in child.get_args() {
            let utf8 = "[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);";
            match arg.to_str() {
                Some(script) if script.starts_with('$') => old.arg(format!(
                    "{utf8} {}",
                    script.replace(
                        "Get-Content -LiteralPath",
                        "Get-Content -Encoding UTF8 -LiteralPath"
                    )
                )),
                _ => old.arg(arg),
            };
        }
        for (key, value) in child.get_envs() {
            if let Some(value) = value {
                old.env(key, value);
            }
        }
        result = child_output(old.current_dir(root), limit);
    }
    let out = result.map_err(|e| format!("{name}: {e}"))?;
    Ok(Output {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        code: if grep && out.status.code() == Some(1) && out.stderr.is_empty() {
            0
        } else {
            out.status.code().unwrap_or(1)
        },
    })
}

/// Only the CLI has this capability. Never replace an existing file.
pub fn write_new(root: &Path, filename: &str, plan: Plan) -> Result<()> {
    use std::io::Write;
    let Snippet(text) = plan else {
        return Err("write expects a snippet".into());
    };
    relative(filename)?;
    let path = Path::new(filename);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = checked_file(root, parent.to_str().ok_or("invalid path")?)?;
    let dest = dir.join(path.file_name().ok_or("missing filename")?);
    std::fs::File::create_new(dest)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|e| format!("{filename}: {e}"))
}

#[test]
fn hanging_child_is_terminated() {
    let mut cmd = if cfg!(windows) {
        let mut cmd = Command::new("pwsh");
        cmd.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 10"]);
        cmd
    } else {
        let mut cmd = Command::new("sleep");
        cmd.arg("10");
        cmd
    };
    let err = child_output(&mut cmd, std::time::Duration::from_millis(100)).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
}
