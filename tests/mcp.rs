#![cfg(feature = "mcp")]
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn stdio_client_can_discover_and_reuse_words() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("some source.txt"), "alpha\nbeta\n").unwrap();
    let global = dir.path().join("dictionary.toml");
    let project = dir.path().join(".supertoken.toml");
    std::fs::write(&global, include_str!("../packs/global.toml")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_st"))
        .env("SUPERTOKEN_DICTIONARY", &global)
        .arg("--root")
        .arg(dir.path())
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut id = 0;
    let mut request = |method: &str, params: Value| -> Value {
        id += 1;
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let response: Value = serde_json::from_str(&line).unwrap();
        if method == "tools/call" {
            let result = &response["result"];
            assert_eq!(result["content"].as_array().unwrap().len(), 1);
            assert!(result.get("structuredContent").is_none());
            if line.contains("st_probe_7834") {
                assert_eq!(line.matches("st_probe_7834").count(), 1);
            }
        }
        assert_eq!(response["id"], id, "{response}");
        assert!(response.get("error").is_none(), "{response}");
        if method == "initialize" {
            writeln!(
                input,
                "{}",
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )
            .unwrap();
        }
        response["result"].clone()
    };
    request(
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"local-test","version":"1"}}),
    );
    let catalog = request("tools/list", json!({}));
    let tools = catalog["tools"].as_array().unwrap();
    assert!(tools.iter().any(|tool| tool["name"] == "st"));
    let display = tools.iter().find(|t| t["name"] == "display").unwrap();
    let ui = &display["_meta"]["ui"];
    assert_eq!(ui["preferredModelDisplayMode"], "inline");
    let view = request("resources/read", json!({"uri":ui["resourceUri"]}));
    assert_eq!(view["contents"][0]["mimeType"], "text/html;profile=mcp-app");
    assert!(
        view["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("ui/notifications/tool-result")
    );
    let code = request(
        "tools/call",
        json!({"name":"display","arguments":{"line":"struct Player"}}),
    );
    assert!(
        code["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("pub struct Player")
    );
    for name in ["st", "display"] {
        let probe = request(
            "tools/call",
            json!({"name":name,"arguments":{"line":"expand st_probe_7834"}}),
        );
        assert_eq!(probe["content"][0]["text"], "st_probe_7834");
    }
    let denied = request(
        "tools/call",
        json!({"name":"display","arguments":{"line":"status"}}),
    );
    assert_eq!(denied["isError"], true);
    let mut call = |line: &str, failed: bool| -> String {
        let response = request("tools/call", json!({"name":"st","arguments":{"line":line}}));
        assert_eq!(
            response["isError"].as_bool().unwrap_or(false),
            failed,
            "{line}: {response}"
        );
        response["content"][0]["text"]
            .as_str()
            .unwrap()
            .trim()
            .to_owned()
    };
    assert!(call("find git changed", false).contains("merge base"));
    call("stats reset", false);
    call("suggest 2", false);
    for _ in 0..2 {
        assert_eq!(
            call("expand repeated phrase for tool", false),
            "repeated phrase for tool"
        );
    }
    assert!(call("stats", false).contains("2 requests"));
    assert!(call("suggest", false).contains("accept 1 NAME"));
    call("accept 1 phrase", false);
    assert_eq!(call("phrase", false), "repeated phrase for tool");
    assert_eq!(
        call("inter say  phrase", false),
        "say  repeated phrase for tool"
    );
    call("suggest off", false);
    assert!(call("preview indexcheck", false).contains("--check"));
    assert_eq!(call("stagefiles", false), "git add --");
    call("leave git", false);
    call("preview tracked", true);
    call("use git", false);
    assert_eq!(
        call("workspace", false),
        dir.path().canonicalize().unwrap().display().to_string()
    );
    call("session text query alpha", false);
    assert_eq!(call("fmt query={query}", false), "query=alpha");
    std::fs::write(dir.path().join("spacing.txt"), "one  two").unwrap();
    assert_eq!(call("match spacing.txt \"one  two\"", false), "1: one  two");
    assert_eq!(
        call("expand One  @query\n  @query and @@ok", false),
        "One  alpha\n  alpha and @ok"
    );
    call("read sample\nstatus", true);
    call("session paths sample some source.txt", false);
    assert_eq!(call("raw sample", false), "alpha\nbeta");
    let mixed = call(
        "batch\nraw sample\nexpand A  @query\nstruct Demo\nsample",
        false,
    );
    for part in [
        "alpha\nbeta",
        "A  alpha",
        "pub struct Demo",
        "some source.txt",
    ] {
        assert!(mixed.contains(part), "{mixed}");
    }
    call("leave pwsh", false);
    call("raw sample", true);
    call("use pwsh", false);
    assert_eq!(call("bind top read sample -- 1 1", false), "alpha");
    assert_eq!(call("top 2 1", false), "beta");
    call("bind top read sample", true);
    call("bind miss read missing.txt", true);
    call("preview miss", true);
    assert_eq!(call("bind project headrow read sample 1 1", false), "alpha");
    assert_eq!(
        call("batch headrow headrow", false).replace("\r\n", "\n"),
        "[1 headrow]\nalpha\n[2 headrow] = [1]"
    );
    let many = call("batch\ntop 1 1\ntop 2 1\nlist paths", false);
    assert!(many.contains("alpha") && many.contains("beta") && many.contains("paths sample"));
    call("batch\nproject text danger no\nheadrow", true);
    call("danger", true);
    call("batch\nbatch headrow headrow", true);
    call("batch", true);
    call(&format!("batch {}", "headrow ".repeat(17)), true);
    call("batch headrow\ntop 1 1", true);
    call("leave pwsh", false);
    call("batch headrow top", true);
    call("use pwsh", false);
    let failed = call("batch\nread missing.txt\ntop 2 1", true);
    assert!(failed.contains("exit 2") && failed.contains("beta"));
    assert_eq!(call("fill match sample @query", false), "1: alpha");
    call("session aliases second read sample 2 1", false);
    assert_eq!(call("second", false), "beta");
    call("capture block read sample 1 2", false);
    std::fs::write(dir.path().join("some source.txt"), "after\n").unwrap();
    assert_eq!(
        call("expand Before  @block// end", false).replace("\r\n", "\n"),
        "Before  alpha\nbeta\n// end"
    );
    assert_eq!(call("read sample 1 1", false), "after");
    call("capture block read sample", true);
    call("leave text", false);
    call("expand @block", true);
    call("use text", false);
    assert_eq!(call("block", false).replace("\r\n", "\n"), "alpha\nbeta");
    call("leave paths", false);
    call("global text shared global value", false);
    assert_eq!(call("shared", false), "global value");
    call("project text shared first  line\n  second", false);
    assert_eq!(call("shared", false), "first  line\n  second");
    call("project text shared overwrite", true);
    assert!(
        std::fs::read_to_string(&global)
            .unwrap()
            .contains("# Copy to")
    );
    std::fs::write(&project, "[text]\nshared='one'").unwrap();
    assert_eq!(call("shared", false), "one");
    std::fs::write(&project, "[text]\nshared='two'").unwrap();
    assert_eq!(call("shared", false), "two");
    std::fs::write(&project, "[").unwrap();
    call("shared", true);
    std::fs::remove_file(&project).unwrap();
    assert_eq!(call("shared", false), "global value");
    std::fs::write(&global, "[text]\nshared='changed'\nquery='external'").unwrap();
    assert_eq!(call("shared", false), "changed");
    assert_eq!(call("query", false), "alpha");
    assert_eq!(call("block", false).replace("\r\n", "\n"), "alpha\nbeta");
    call("second", true);
    call("use paths", false);
    assert!(call("preview changed main sample", false).contains("some source.txt"));
    call("session paths sample bad.txt", true);
    assert!(call("struct Player", false).contains("pub struct Player"));
    call("write out.rs struct Player", true);
    assert!(!dir.path().join("out.rs").exists());
    std::fs::write(&global, "[text]\nshared='live display'").unwrap();
    let displayed = request(
        "tools/call",
        json!({"name":"display","arguments":{"line":"shared"}}),
    );
    assert_eq!(displayed["content"][0]["text"], "live display");
    drop(input);
    assert!(child.wait().unwrap().success());
}
