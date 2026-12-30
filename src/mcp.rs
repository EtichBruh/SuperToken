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
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
        )
        .with_instructions("Use st for local requests. Use display for visible snippets.")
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
    #[tool(description="Display a snippet, captured word or expand TEXT with @word.", meta=display_meta())]
    fn display(&self, Parameters(input): Parameters<Request>) -> Result<String, String> {
        if input.line.len() > 8192 || input.line.contains('\0') {
            return Err("invalid display request".into());
        }
        let mut session = self.0.lock().map_err(|_| "session unavailable")?;
        session.refresh()?;
        let plan = if let Some(text) = input.line.strip_prefix("expand ") {
            session.resolve(&["expand", text])?
        } else {
            session.resolve(&input.line.split_whitespace().collect::<Vec<_>>())?
        };
        match plan {
            supertoken::Plan::Snippet(value) if value.len() <= 65536 => {
                session.record_display(&input.line, &value);
                Ok(value)
            }
            supertoken::Plan::Snippet(_) => Err("display exceeds 64 KiB".into()),
            _ => Err("display only accepts text or snippets. Capture the result first".into()),
        }
    }

    #[tool(
        description = "Git, PowerShell, snippets. find WORD, batch WORD WORD or batch then one request per line. bind [SCOPE] NAME VERB ... [-- ARGS] saves after success. session|project|global GROUP WORD VALUE (last two write files). capture NAME REQUEST, expand @NAME. stats, suggest [N|off], accept ID NAME."
    )]
    async fn st(&self, Parameters(input): Parameters<Request>) -> Result<String, String> {
        let session = self.0.clone();
        tokio::task::spawn_blocking(move || {
            session
                .lock()
                .map_err(|_| "session unavailable")?
                .line(&input.line)
        })
        .await
        .map_err(|e| e.to_string())?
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
