//! Transport adapters for the common Rivo engine.
use anyhow::Result;
use rivo_engine::Engine;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt, model::*, service::RequestContext};
use std::sync::Arc;

#[derive(Clone)]
pub struct Handler {
    engine: Arc<Engine>,
    session: rivo_engine::Session,
    tools: Arc<Vec<Tool>>,
}
impl Handler {
    pub fn new(engine: Arc<Engine>) -> Result<Self> {
        let tools = engine
            .descriptors()
            .into_iter()
            .map(serde_json::from_value)
            .collect::<serde_json::Result<_>>()?;
        Ok(Self {
            engine,
            session: Default::default(),
            tools: Arc::new(tools),
        })
    }
    /// Bind a private host connection. Public HTTP and stdio services use
    /// an unprivileged session by default.
    pub fn with_session(mut self, session: rivo_engine::Session) -> Self {
        self.session = session;
        self
    }
}
impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("rivo",env!("CARGO_PKG_VERSION")))
            .with_instructions("Project-scoped headless development tools. Supply projectPath when multiple roots are configured. Coordinates are 1-based UTF-16.")
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _ctx: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.as_ref().clone()))
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if !self.engine.exposed(&request.name) {
            return Err(ErrorData::invalid_params(
                format!("Unknown tool: {}", request.name),
                None,
            ));
        }
        let args = serde_json::Value::Object(request.arguments.unwrap_or_default());
        let cancel = ctx.ct.child_token();
        let _guard = cancel.clone().drop_guard();
        let response = match self
            .engine
            .invoke_in_session(&request.name, args, cancel, self.session.clone())
            .await
        {
            Ok(rivo_engine::ToolReply {
                value: serde_json::Value::String(text),
                ..
            }) => CallToolResult::success(vec![ContentBlock::text(text)]),
            Ok(reply) if !self.engine.enhanced() => {
                let text = reply
                    .idea_json()
                    .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
                let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
                // The IDEA router always returns text. Direct calls also
                // expose the same data in structuredContent.
                if request.name != "execute_tool" && reply.value.is_object() {
                    result.structured_content = Some(reply.value);
                }
                result
            }
            Ok(reply) if reply.value.is_object() => CallToolResult::structured(reply.value),
            Ok(reply) => CallToolResult::success(vec![ContentBlock::text(reply.value.to_string())]),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(format!("{e:#}"))]),
        };
        Ok(response.into())
    }
}

pub async fn stdio(engine: Arc<Engine>) -> Result<()> {
    let service = Handler::new(engine)?
        .serve(rmcp::transport::stdio_pipes())
        .await?;
    service.waiting().await?;
    Ok(())
}

mod http;
pub use http::serve;
