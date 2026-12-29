use rmcp::{ServiceExt, handler::server::wrapper::Parameters, schemars, tool, tool_router};
use std::sync::{Arc, Mutex};
use supertoken::Session;

#[derive(Clone)]
struct Server(Arc<Mutex<Session>>);

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Request {
    line: String,
}

use rmcp::model::{
    ErrorData, ListResourcesResult, MetaObject, PaginatedRequestParams, ReadResourceRequestParams,
    ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, ServerCapabilities,
    ServerConfig,
};
use rmcp::{RoleServer, ServerHandler, service::RequestContext, tool_handler};

const URI: &str = "ui://supertoken/result-v1.html";
const MIME: &str = "text/html;profile=mcp-app";

fn display_meta() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.0.insert(
        "ui".into(),
        serde_json::json!({
            "resourceUri": URI, "preferredModelDisplayMode": "inline"
        }),
    );
    meta.0.insert("openai/outputTemplate".into(), URI.into());
    meta
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().enable_resources().build())
            .with_instructions("SuperToken operates in the current local workspace. Use st for lookups and capture. Use display for a user-facing snippet or expanded answer. Only reference known text names. If the client omits the inline view, the result also contains plain text.")
    }

    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(vec![
            Resource::new(URI, "SuperToken result").with_mime_type(MIME),
        ]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        if request.uri != URI {
            return Err(ErrorData::resource_not_found("Unknown view", None));
        }
        Ok(ReadResourceResponse::Complete(ReadResourceResult::new(
            vec![
                ResourceContents::text(include_str!("../ui/result.html"), URI).with_mime_type(MIME),
            ],
        )))
    }
}

#[tool_router]
impl Server {
    #[tool(description="Display an expanded answer or code snippet inline. Use line 'expand TEXT with @word', a saved text word or 'struct Player'. For a command, first use st capture WORD REQUEST, then display WORD.", meta=display_meta())]
    fn display(&self, Parameters(input): Parameters<Request>) -> Result<String, String> {
        if input.line.len() > 8192 || input.line.contains('\0') {
            return Err("invalid display request".into());
        }
        let session = self.0.lock().map_err(|_| "session unavailable")?;
        let plan = if let Some(text) = input.line.strip_prefix("expand ") {
            session.resolve(&["expand", text])?
        } else {
            session.resolve(&input.line.split_whitespace().collect::<Vec<_>>())?
        };
        match plan {
            supertoken::Plan::Snippet(value) if value.len() <= 65536 => Ok(value),
            supertoken::Plan::Snippet(_) => Err("display exceeds 64 KiB".into()),
            _ => Err("display only accepts text or snippets. Capture the result first".into()),
        }
    }

    #[tool(
        description = "SuperToken for local read-only Git, PowerShell and snippets. Try workspace, list, find WORD, preview REQUEST, read PATH START COUNT, changed REF PATH. Session: remember text WORD VALUE, capture WORD REQUEST, expand multiline TEXT with @word, fill VERB ARGS with @word inside an argument. Return expanded text when asked. No shell syntax or file writes."
    )]
    async fn st(&self, Parameters(input): Parameters<Request>) -> Result<String, String> {
        let body = input
            .line
            .trim_start_matches([' ', '\t'])
            .strip_prefix("expand")
            .and_then(|s| s.strip_prefix(char::is_whitespace));
        if input.line.len() > 8192
            || input.line.contains('\0')
            || (body.is_none() && input.line.contains(['\r', '\n']))
        {
            return Err("expected up to 8192 bytes. Only expand accepts multiline text".into());
        }
        let args: Vec<_> = input.line.split_whitespace().collect();
        let (root, plan, capture) = {
            let mut session = self.0.lock().map_err(|_| "session unavailable")?;
            let (plan, capture) = match args.as_slice() {
                ["capture", name, rest @ ..] => (session.resolve(rest)?, Some(*name)),
                ["expand", ..] => (
                    session.resolve(&["expand", body.unwrap_or_default()])?,
                    None,
                ),
                _ => (session.request(&args, true)?, None),
            };
            (session.root().to_owned(), plan, capture)
        };
        let out = tokio::task::spawn_blocking(move || supertoken::run(&root, plan))
            .await
            .map_err(|e| e.to_string())??;
        if let Some(name) = capture
            && out.code == 0
        {
            if out.stdout.len() > 65536 || !out.stderr.is_empty() {
                return Err("capture requires at most 64 KiB of stdout and no stderr".into());
            }
            let saved = self
                .0
                .lock()
                .map_err(|_| "session unavailable")?
                .request(&["remember", "text", name, &out.stdout], true)?;
            return Ok(saved.preview());
        }
        let mut text = out.stdout + &out.stderr;
        if text.len() > 65536 {
            text.truncate(text.floor_char_boundary(65536));
            text.push_str("\n[truncated at 64 KiB]");
        }
        if out.code != 0 {
            Err(format!("exit {}\n{text}", out.code))
        } else if text.is_empty() {
            Ok("(empty)".into())
        } else {
            Ok(text)
        }
    }
}

#[tokio::main(flavor = "current_thread")]
pub async fn serve(session: Session) -> Result<(), String> {
    Server(Arc::new(Mutex::new(session)))
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|e| e.to_string())?
        .waiting()
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}
