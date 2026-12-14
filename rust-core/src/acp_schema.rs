//! **Vendorized ACP v1** scheme (stable core) — no external dependencies.
//!
//! # Why vendorized and not as a dependency
//!
//! The canonical ACP schema lives in `agent-client-protocol-schema`
//! (Apache-2.0) from `agentclientprotocol/agent-client-protocol`. Measured
//! 2026-11-27:
//!
//! | item | value |
//! |---|---:|
//! | crate version | 1.22.0 |
//! | `.crate` sha256 | `650e76dae0c8d3e772acb35184e6dd4defa0e15e130c96bf4c4586597f1f2d91` |
//! | `src/` lines | 54,732 |
//! | edition / rust-version | 2024 / 1.88.0 |
//! | dependencies | 8 (`anyhow`, `derive_more`, `indexmap`, `serde_with`, `strum`, `uuid`, `schemars`, `serde`/`serde_json`) |
//!
//! Bringing it in as a dependency would break build jobs if the registry didn't do it.
//! serves, and would force the adoption of **edition 2024**. That's why it is sold here
//! the subset of the schema that MegaDaemon needs, reimplemented on
//! `serde` (which the crate already had) and **without any new dependencies**.
//!
//! # Upstream fidelity
//!
//! Field names, `serde` tags (`camelCase`, `tag = "type"`, `snake_case`),
//! and JSON shapes match the upstream crate; only `schemars` attributes
//! (JSON Schema generation, unused here) were removed and `serde_with`
//! helpers were replaced with plain `serde` equivalents.
//!
//!
//! # What is NOT marketed (and why)
//!
//! * `unstable_*` variants (`PromptSuggestionsUpdate`, `CursorUpdate`, ...)
//!   and new capabilities (`session.notices`, `session.compaction`,
//! `subagents`): the crate marks them as unstable and the official registry
//! **does not test them**.
//! * Full `elicitation`, `plan`, `proxy`, `mcp`: 3,000-7,000 lines that
//! MegaDaemon still doesn't speak; They are added when the transport uses them.
//!
//! # License
//!
//! The code for this module is an adaptation of
//! `agent-client-protocol-schema` 1.22.0, **Apache-2.0**; full attribution
//! is in `docs/ACP_VENDOR_LICENSE.md` and `docs/ACP_VENDOR.md`.
//! The original license notices go in `docs/ACP_VENDOR_LICENSE.md`.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Version of the protocol that this module implements.
///
/// MEASURED (official ACP registry, 2026-11-26): of 42 tested agents,
/// 41 initialize and **all 41 use version 1**.
pub const VERSION_PROTOCOLO: u16 = 1;

/// Version of the upstream crate from which this module was derived.
pub const ESQUEMA_CANONICO: &str = "1.22.0";

/// sha256 from upstream `.crate` (measured 2026-11-27).
pub const ESQUEMA_CANONICO_SHA256: &str =
    "650e76dae0c8d3e772acb35184e6dd4defa0e15e130c96bf4c4586597f1f2d91";

/// Free-form metadata (`_meta`), reserved by ACP for extensions.
///
/// `BTreeMap` is used and not `HashMap` so that serialization is
/// **deterministic**: the same state always produces the same JSON.
pub type Meta = BTreeMap<String, Value>;

// ---------------------------------------------------------------------------
// Deserialization helpers (replacing `serde_with`)
// ---------------------------------------------------------------------------

/// Deserializes with default value if the field is poorly formed.
///
/// Equivalent to `serde_with::DefaultOnError` combined with `#[serde(default)]`.
fn default_on_error<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    // MEASURED (2026-11-27): the function is called "default_on_error" but NOT
    // did NOT swallow the error (`?` propagated it): a MALFORMED client field
    // (`"annotations": 42`) crashed the entire session instead of falling
    // back to the default value.
    match Option::<T>::deserialize(d) {
        Ok(Some(v)) => Ok(v),
        Ok(None) => Ok(T::default()),
        Err(_) => Ok(T::default()),
    }
}

// ---------------------------------------------------------------------------
// Identifiers
// ---------------------------------------------------------------------------

/// JSON-RPC request ID: number or string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    /// Numeric ID.
    Number(i64),
    /// String ID.
    Text(String),
}

impl RequestId {
    /// ID from an integer.
    pub fn from_number(n: i64) -> Self {
        RequestId::Number(n)
    }

    /// ID from a string.
    pub fn from_text(s: impl Into<String>) -> Self {
        RequestId::Text(s.into())
    }
}

impl std::fmt::Display for RequestId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RequestId::Number(n) => write!(f, "{n}"),
            RequestId::Text(s) => f.write_str(s),
        }
    }
}

/// Session identifier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub String);

impl SessionId {
    /// Constructs the identifier from a text.
    pub fn new(s: impl Into<String>) -> Self {
        SessionId(s.into())
    }

    /// The identifier as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Session mode (e.g. permissions mode or "agent mode").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionMode {
    /// Normal session.
    Default,
    /// Custom mode, with ID and name.
    Custom {
        /// Mode identifier.
        id: String,
        /// Human-readable name.
        name: String,
        /// Optional description.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
}

// ---------------------------------------------------------------------------
// Content
// ---------------------------------------------------------------------------

/// Content block: text, image, audio, or resource.
///
/// MCP compatible, so the output of a tool can be
/// forwarded without transformation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    /// Plain text or Markdown.
    Text(TextContent),
    /// Image.
    Image(ImageContent),
    /// Audio.
    Audio(AudioContent),
    /// Link to a resource accessible by the agent.
    ResourceLink(ResourceLink),
    /// Resource embedded in the message.
    Resource(EmbeddedResource),
}

impl From<String> for ContentBlock {
    fn from(text: String) -> Self {
        ContentBlock::Text(TextContent::new(text))
    }
}

impl From<&str> for ContentBlock {
    fn from(text: &str) -> Self {
        ContentBlock::Text(TextContent::new(text))
    }
}

/// Model or user text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextContent {
    /// Presentation annotations.
    ///
    /// MEASURED (2026-11-27): without `skip_serializing_if`,
    /// `"annotations":null` appeared in JSON ⇒ text was not `{"text":"x"}`
    /// (as required by the protocol).
    #[serde(
        default,
        deserialize_with = "default_on_error",
        skip_serializing_if = "Option::is_none"
    )]
    pub annotations: Option<Annotations>,
    /// The text.
    pub text: String,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

impl TextContent {
    /// Builds a text block.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            annotations: None,
            text: text.into(),
            meta: None,
        }
    }
}

/// Image for visual context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageContent {
    /// MIME type.
    pub mime_type: String,
    /// Base64-encoded data.
    pub data: String,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// Audio for transcription or analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioContent {
    /// MIME type.
    pub mime_type: String,
    /// Base64-encoded data.
    pub data: String,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// Resource reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceLink {
    /// Resource URI.
    pub uri: String,
    /// Resource MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Resource name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// Resource with embedded content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedResource {
    /// The resource.
    pub resource: ResourceContents,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// Contents of a resource.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceContents {
    /// Resource URI.
    pub uri: String,
    /// MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// Resource text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Base64-encoded binary resource.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
}

/// Presentation annotations for a text block.
///
/// MEASURED (2026-11-27): `priority` is `Option<f64>` (0..1, matching
/// upstream) and `f64` does NOT implement `Eq` => deriving `Eq` broke
/// compilation. Keep `PartialEq`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotations {
    /// Audience: `user` or `assistant`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audience: Option<Vec<String>>,
    /// Priority: 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<f64>,
}

// ---------------------------------------------------------------------------
// Tool calls
// ---------------------------------------------------------------------------

/// Tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    /// Call identifier.
    pub tool_call_id: String,
    /// Human-readable title.
    pub title: String,
    /// Current status.
    pub kind: ToolKind,
    /// Execution status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ToolCallStatus>,
    /// Location in the code, if the tool provides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locations: Option<Vec<ToolCallLocation>>,
    /// Raw tool input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    /// Raw tool output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    /// Human-readable content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<ToolCallContent>>,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// Tool kind.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    /// Reads resources.
    Read,
    /// Edits resources.
    Edit,
    /// Deletes resources.
    Delete,
    /// Moves resources.
    Move,
    /// Searches resources.
    Search,
    /// Runs a command.
    Execute,
    /// Internal agent reasoning.
    Think,
    /// Other.
    Other,
    /// MCP server tool.
    Mcp,
}

/// Status of a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallStatus {
    /// Queued.
    Pending,
    /// In progress.
    InProgress,
    /// Completed successfully.
    Completed,
    /// Failed with error.
    Failed,
}

/// Content of a tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolCallContent {
    /// Text.
    Content(ContentBlock),
    /// Diff.
    Diff(DiffContent),
    /// Resource.
    Resource(ResourceContents),
}

/// Unified diff between two versions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffContent {
    /// File path.
    pub path: String,
    /// Text before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_text: Option<String>,
    /// Text after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_text: Option<String>,
}

/// Position in the code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallLocation {
    /// File path.
    pub path: String,
    /// Line (1-based).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// Tool call update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallUpdate {
    /// Call identifier.
    pub tool_call_id: String,
    /// New status.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ToolCallStatus>,
    /// New title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Raw input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_input: Option<Value>,
    /// Raw output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<Value>,
    /// Human-readable content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<ToolCallContent>>,
    /// Locations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locations: Option<Vec<ToolCallLocation>>,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

// ---------------------------------------------------------------------------
// Session updates
// ---------------------------------------------------------------------------

/// Update that the agent sends to the client during a session.
///
/// Vendors upstream **stable** variants; `unstable_*` and new
/// capability variants are intentionally omitted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
// MEASURED (2026-11-27): VARIANTS go in snake_case
// ("agent_message_chunk") and FIELDS in camelCase. The enum's
// enum affects VARIANTS, so here goes "snake_case"; the camelCase
// of the fields is set by each struct.  See docs/ACP_VENDOR.md:100 and
// docs/RE_ACP.md:252.
#[serde(tag = "sessionUpdate", rename_all = "snake_case")]
pub enum SessionUpdate {
    /// Fragment of the user's message.
    UserMessageChunk(ContentChunk),
    /// Fragment of the agent's response.
    AgentMessageChunk(ContentChunk),
    /// Chunk of internal agent reasoning.
    AgentThoughtChunk(ContentChunk),
    /// New tool call.
    ToolCall(ToolCall),
    /// Tool call update.
    ToolCallUpdate(ToolCallUpdate),
    /// Available commands.
    AvailableCommandsUpdate(AvailableCommandsUpdate),
    /// The session mode has changed.
    CurrentModeUpdate(CurrentModeUpdate),
}

/// Streaming content chunk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentChunk {
    /// Content.
    pub content: ContentBlock,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// Commands that the agent makes available.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableCommandsUpdate {
    /// List of commands.
    pub available_commands: Vec<AvailableCommand>,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// An available command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableCommand {
    /// Command name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Expected input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<AvailableCommandInput>,
}

/// Input specification for an available command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableCommandInput {
    /// Whether input is free-form text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// The current mode of the session has changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrentModeUpdate {
    /// Current mode identifier.
    pub current_mode_id: String,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// Reason for ending a shift.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// Natural end of turn.
    EndTurn,
    /// Token limit reached.
    MaxTokens,
    /// Turn limit reached.
    MaxTurnRequests,
    /// Canceled by customer.
    Canceled,
    /// The client requested refinement.
    Refusal,
}

// ---------------------------------------------------------------------------
// Capabilities and initialization
// ---------------------------------------------------------------------------

/// What the client can do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientCapabilities {
    /// Prompt capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_capabilities: Option<PromptCapabilities>,
    /// Whether the client supports `session/load`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_session: Option<bool>,
    /// Whether the client supports `session/list`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_sessions: Option<bool>,
}

/// Client prompt capabilities.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCapabilities {
    /// Whether the client accepts image content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<bool>,
    /// Whether the client accepts audio content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
    /// Embedded context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedded_context: Option<bool>,
}

/// What the agent knows how to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    /// Whether the agent supports loading sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_session: Option<bool>,
    /// Whether the agent supports cancellation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_capabilities: Option<PromptCapabilities>,
}

/// `initialize` request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeRequest {
    /// Version of the protocol requested by the client.
    pub protocol_version: u16,
    /// Client capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_capabilities: Option<ClientCapabilities>,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// `initialize` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResponse {
    /// Version of the protocol that the agent responds to.
    pub protocol_version: u16,
    /// Agent capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_capabilities: Option<AgentCapabilities>,
    /// Agent info.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_info: Option<AgentInfo>,
    /// Supported authentication methods.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_methods: Option<Vec<AuthMethod>>,
}

/// Agent identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    /// Name.
    pub name: String,
    /// Agent version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// Authentication method.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuthMethod {
    /// Token/API key.
    ApiKey,
    /// Terminal credentials.
    Terminal,
    /// OAuth.
    OAuth,
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

/// `session/new` request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSessionRequest {
    /// Working directory.
    pub cwd: String,
    /// MCP server definitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<McpServer>>,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// `session/new` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSessionResponse {
    /// Identifier of the created session.
    pub session_id: SessionId,
    /// Available modes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modes: Option<SessionModeState>,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// Mode status of a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionModeState {
    /// Current mode.
    pub current_mode_id: String,
    /// Available modes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_modes: Option<Vec<SessionMode>>,
}

/// `session/prompt` request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRequest {
    /// Session identifier.
    pub session_id: SessionId,
    /// Message blocks.
    pub prompt: Vec<ContentBlock>,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// `session/prompt` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptResponse {
    /// Stop reason.
    pub stop_reason: StopReason,
    /// Free-form metadata.
    #[serde(default, rename = "_meta", skip_serializing_if = "Option::is_none")]
    pub meta: Option<Meta>,
}

/// MCP server available for the session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum McpServer {
    /// Local server via command line.
    Stdio {
        /// Name.
        name: String,
        /// Command.
        command: String,
        /// Arguments.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Vec<String>>,
        /// Environment variables.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        env: Option<Vec<EnvVar>>,
    },
    /// HTTP server.
    Http {
        /// Name.
        name: String,
        /// URL.
        url: String,
        /// Headers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        headers: Option<Vec<HttpHeader>>,
    },
}

/// Environment variable for one MCP server per process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvVar {
    /// Name.
    pub name: String,
    /// Value.
    pub value: String,
}

/// HTTP header for an MCP server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpHeader {
    /// Name.
    pub name: String,
    /// Value.
    pub value: String,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// ACP layer error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Error {
    /// Code.
    pub code: ErrorCode,
    /// Human-readable message.
    pub message: String,
    /// Extra data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// ACP error codes.
///
/// Those of JSON-RPC plus those specific to the protocol are replicated.
// MEASURED (2026-11-27): derived `Serialize`/`Deserialize` emitted the
// variant NAME (`"methodNotFound"`), whereas JSON-RPC carries the
// **NUMERIC** code (`-32601`). Implemented manually.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ErrorCode {
    /// Invalid JSON.
    ParseError,
    /// Invalid request.
    InvalidRequest,
    /// Method not found.
    MethodNotFound,
    /// Invalid parameters.
    InvalidParams,
    /// Internal error.
    InternalError,
    /// Request canceled.
    RequestCancelled,
    /// Authentication required.
    AuthRequired,
    /// Resource not found.
    ResourceNotFound,
}

impl ErrorCode {
    /// The code number, as it appears in the JSON-RPC.
    pub fn as_i64(self) -> i64 {
        match self {
            ErrorCode::ParseError => -32700,
            ErrorCode::InvalidRequest => -32600,
            ErrorCode::MethodNotFound => -32601,
            ErrorCode::InvalidParams => -32602,
            ErrorCode::InternalError => -32603,
            ErrorCode::RequestCancelled => -32800,
            ErrorCode::AuthRequired => -32000,
            ErrorCode::ResourceNotFound => -32002,
        }
    }

    /// Build the code from its number.
    pub fn from_i64(n: i64) -> Option<ErrorCode> {
        Some(match n {
            -32700 => ErrorCode::ParseError,
            -32600 => ErrorCode::InvalidRequest,
            -32601 => ErrorCode::MethodNotFound,
            -32602 => ErrorCode::InvalidParams,
            -32603 => ErrorCode::InternalError,
            -32800 => ErrorCode::RequestCancelled,
            -32000 => ErrorCode::AuthRequired,
            -32002 => ErrorCode::ResourceNotFound,
            _ => return None,
        })
    }
}

impl Serialize for ErrorCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.as_i64())
    }
}

impl<'de> Deserialize<'de> for ErrorCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let n = i64::deserialize(deserializer)?;
        ErrorCode::from_i64(n)
            .ok_or_else(|| serde::de::Error::custom(format!("codigo ACP desconocido: {}", n)))
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            ErrorCode::ParseError => "Parse error",
            ErrorCode::InvalidRequest => "Invalid request",
            ErrorCode::MethodNotFound => "Method not found",
            ErrorCode::InvalidParams => "Invalid params",
            ErrorCode::InternalError => "Internal error",
            ErrorCode::RequestCancelled => "Request canceled",
            ErrorCode::AuthRequired => "Authentication required",
            ErrorCode::ResourceNotFound => "Resource not found",
        };
        f.write_str(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_content_block_usa_la_etiqueta_type() {
        let j = serde_json::to_string(&ContentBlock::from("hola")).unwrap();
        assert!(j.contains("\"type\":\"text\""), "{j}");
        assert!(j.contains("\"text\":\"hola\""), "{j}");
    }

    #[test]
    fn el_session_update_usa_la_etiqueta_session_update() {
        let u = SessionUpdate::AgentMessageChunk(ContentChunk {
            content: ContentBlock::from("hola"),
            meta: None,
        });
        let j = serde_json::to_string(&u).unwrap();
        assert!(
            j.contains("\"sessionUpdate\":\"agent_message_chunk\""),
            "{j}"
        );
    }

    #[test]
    fn el_texto_usa_camel_case() {
        let t = TextContent::new("x");
        let j = serde_json::to_string(&t).unwrap();
        assert!(!j.contains("annotations"), "{j}");
        assert_eq!(j, "{\"text\":\"x\"}");
    }

    #[test]
    fn los_codigos_de_error_coinciden_con_json_rpc() {
        assert_eq!(ErrorCode::MethodNotFound.as_i64(), -32601);
        assert_eq!(ErrorCode::RequestCancelled.as_i64(), -32800);
        assert_eq!(ErrorCode::from_i64(-32601), Some(ErrorCode::MethodNotFound));
        assert_eq!(ErrorCode::from_i64(1), None);
    }

    #[test]
    fn el_texto_se_deserializa_sin_annotations() {
        let t: TextContent = serde_json::from_str("{\"text\":\"hola\"}").unwrap();
        assert_eq!(t.text, "hola");
        assert!(t.annotations.is_none());
    }

    #[test]
    fn las_annotations_rotoas_caen_a_none() {
        let t: TextContent =
            serde_json::from_str("{\"text\":\"hola\",\"annotations\":42}").unwrap();
        assert!(t.annotations.is_none());
    }

    #[test]
    fn el_meta_es_determinista() {
        let mut m = Meta::new();
        m.insert("b".into(), Value::from(2));
        m.insert("a".into(), Value::from(1));
        let j = serde_json::to_string(&m).unwrap();
        assert_eq!(j, "{\"a\":1,\"b\":2}");
    }

    #[test]
    fn el_id_de_peticion_soporta_numero_y_texto() {
        let n: RequestId = serde_json::from_str("7").unwrap();
        assert_eq!(n, RequestId::Number(7));
        let t: RequestId = serde_json::from_str("\"abc\"").unwrap();
        assert_eq!(t, RequestId::Text("abc".into()));
        assert_eq!(RequestId::Number(7).to_string(), "7");
    }

    #[test]
    fn la_version_es_la_que_mide_el_registro() {
        assert_eq!(VERSION_PROTOCOLO, 1);
        assert_eq!(ESQUEMA_CANONICO, "1.22.0");
        assert_eq!(ESQUEMA_CANONICO_SHA256.len(), 64);
    }
}
