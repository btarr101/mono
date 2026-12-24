use std::{borrow::Cow, sync::Arc};

use control_tower_plugin::{ControlTowerPluginHost, PluginTool};
use rmcp::{
    ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::{RequestContext, RoleServer},
};
use serde_json::Value;

const SERVER_INSTRUCTIONS: &str = include_str!("../prompts/server-instructions.md");

#[derive(Clone)]
pub struct ControlTowerMcpServer {
    plugins: ControlTowerPluginHost,
}

impl ControlTowerMcpServer {
    pub fn new(plugins: ControlTowerPluginHost) -> Self {
        Self { plugins }
    }

    /// Lists the tools currently advertised by available plugins.
    pub async fn tools(&self) -> Vec<Tool> {
        self.plugins.list_tools().await.into_iter().map(plugin_tool_to_tool).collect()
    }

    /// Routes a namespaced tool call to the plugin that owns its namespace.
    pub async fn call(&self, name: &str, arguments: Value) -> Result<Value, String> {
        let plugin_id = self
            .plugins
            .plugin_for_tool(name)
            .await
            .map_err(|error| format!("{error:#}"))?;
        self.plugins
            .call_tool_with_timeout(&plugin_id, name, &arguments, None)
            .await
            .map_err(|error| format!("{error:#}"))
    }
}

fn plugin_tool_to_tool(tool: PluginTool) -> Tool {
    let schema = tool.input_schema.as_object().cloned().unwrap_or_default();
    Tool::new_with_raw(
        tool.name,
        tool.description.map(Cow::Owned),
        Arc::new(schema),
    )
}

impl ServerHandler for ControlTowerMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("control-tower", env!("CARGO_PKG_VERSION")))
            .with_instructions(SERVER_INSTRUCTIONS.to_string())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, rmcp::ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools().await))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        let arguments = request.arguments.map(Value::Object).unwrap_or(Value::Null);
        match self.call(&request.name, arguments).await {
            Ok(value) => {
                let text = serde_json::to_string(&value).unwrap_or_else(|error| format!("encode response: {error}"));
                Ok(CallToolResult::success(vec![ContentBlock::text(text)]).into())
            }
            Err(error) => Ok(CallToolResult::error(vec![ContentBlock::text(error)]).into()),
        }
    }
}
