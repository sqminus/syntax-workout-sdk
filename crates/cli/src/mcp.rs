//! A minimal MCP server: JSON-RPC 2.0 over stdio, one JSON message per line.
//!
//! Methods: `initialize`, `notifications/initialized`, `ping`, `tools/list`,
//! `tools/call`, `resources/list`, `resources/read`. Tools wrap the CLI
//! commands and return their JSON as `structuredContent` plus the same JSON
//! as text. A command failure is a tool result with `isError: true`, so the
//! model can read the message; an unknown tool or a malformed request is a
//! JSON-RPC error. Every tool works on the vault the server started with.

use std::fs;
use std::io::{self, BufRead, Write};

use serde_json::{Map, Value, json};

use crate::commands::CommandResult;
use crate::vault::Vault;

/// MCP protocol versions this server accepts, newest first.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// JSON-RPC: invalid JSON.
pub const PARSE_ERROR: i64 = -32700;
/// JSON-RPC: not a valid request object.
pub const INVALID_REQUEST: i64 = -32600;
/// JSON-RPC: unknown method.
pub const METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC: invalid method parameters.
pub const INVALID_PARAMS: i64 = -32602;
/// MCP: unknown resource URI.
pub const RESOURCE_NOT_FOUND: i64 = -32002;

/// Resource URI for `next.md`.
pub const NEXT_URI: &str = "syntax://vault/next";
/// Resource URI for the coach profile.
pub const COACH_URI: &str = "syntax://vault/coach";
/// Resource URI for `goals.md`.
pub const GOALS_URI: &str = "syntax://vault/goals";
/// Resource URI for `schedule.md`.
pub const SCHEDULE_URI: &str = "syntax://vault/schedule";

/// Reads newline-delimited JSON-RPC from `input` until EOF.
pub fn serve(vault: &Vault, input: &mut dyn BufRead, output: &mut dyn Write) -> io::Result<()> {
    let mut server = Server::new(vault.clone());
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            return Ok(());
        }
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = server.handle_line(&line) {
            let text = serde_json::to_string(&response).map_err(io::Error::other)?;
            writeln!(output, "{text}")?;
            output.flush()?;
        }
    }
}

/// MCP session state for one stdio connection.
pub struct Server {
    vault: Vault,
    /// Whether `initialize` has completed.
    pub initialized: bool,
}

fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message.into() } })
}

fn error_data(id: Value, code: i64, message: impl Into<String>, data: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message.into(), "data": data },
    })
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

impl Server {
    /// Creates an uninitialized server for `vault`.
    pub fn new(vault: Vault) -> Self {
        Self {
            vault,
            initialized: false,
        }
    }

    /// Handles one line. `None` means nothing to write (notifications).
    pub fn handle_line(&mut self, line: &str) -> Option<Value> {
        match serde_json::from_str::<Value>(line) {
            Ok(Value::Array(batch)) => {
                if batch.is_empty() {
                    return Some(error(Value::Null, INVALID_REQUEST, "empty batch"));
                }
                let responses: Vec<Value> = batch
                    .into_iter()
                    .filter_map(|message| self.handle(message))
                    .collect();
                (!responses.is_empty()).then_some(Value::Array(responses))
            }
            Ok(message) => self.handle(message),
            Err(err) => Some(error(
                Value::Null,
                PARSE_ERROR,
                format!("parse error: {err}"),
            )),
        }
    }

    /// Handles one JSON-RPC message.
    pub fn handle(&mut self, message: Value) -> Option<Value> {
        let Value::Object(object) = message else {
            return Some(error(
                Value::Null,
                INVALID_REQUEST,
                "request must be an object",
            ));
        };
        let id = match object.get("id") {
            None => None,
            Some(id @ (Value::String(_) | Value::Number(_))) => Some(id.clone()),
            Some(_) => {
                return Some(error(
                    Value::Null,
                    INVALID_REQUEST,
                    "id must be a string or a number",
                ));
            }
        };
        if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return id
                .or(Some(Value::Null))
                .map(|id| error(id, INVALID_REQUEST, "jsonrpc must be \"2.0\""));
        }
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            if object.contains_key("result") || object.contains_key("error") {
                return None;
            }
            return Some(error(
                id.unwrap_or(Value::Null),
                INVALID_REQUEST,
                "method must be a string",
            ));
        };
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        if !matches!(params, Value::Null | Value::Object(_) | Value::Array(_)) {
            return id.map(|id| error(id, INVALID_REQUEST, "params must be an object or array"));
        }
        let Some(id) = id else {
            if method == "notifications/initialized" {
                self.initialized = true;
            }
            return None;
        };
        Some(match self.dispatch(method, &params) {
            Ok(result) => success(id, result),
            Err((code, message, data)) => match data {
                Some(data) => error_data(id, code, message, data),
                None => error(id, code, message),
            },
        })
    }

    fn dispatch(
        &mut self,
        method: &str,
        params: &Value,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        match method {
            "initialize" => {
                let requested = params.get("protocolVersion").and_then(Value::as_str);
                let version = requested
                    .filter(|version| PROTOCOL_VERSIONS.contains(version))
                    .unwrap_or(PROTOCOL_VERSIONS[0]);
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "listChanged": false, "subscribe": false },
                    },
                    "serverInfo": { "name": "syntax", "version": crate::VERSION },
                    "instructions": "Tools read a Syntax workout vault (workouts/*.workout.md, programs/, next.md, coach.md, goals.md, schedule.md). \
                Weights are kilograms; e1RM is Epley w*(1+r/30); warmup sets are excluded. \
                Use syntax_next_set to plan the next session; exercise names are matched case-insensitively against vault history. \
                Use syntax_goal_set for goals and syntax_schedule_set for multi-day plans (one entry per YYYY-MM-DD date, linked to a goal id and optional routine).",
                }))
            }
            "ping" => Ok(json!({})),
            "notifications/initialized" => {
                self.initialized = true;
                Ok(json!({}))
            }
            "tools/list" => Ok(json!({ "tools": tool_definitions() })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).ok_or((
                    INVALID_PARAMS,
                    "tools/call requires params.name".to_string(),
                    None,
                ))?;
                let arguments = match params.get("arguments") {
                    None | Some(Value::Null) => Map::new(),
                    Some(Value::Object(map)) => map.clone(),
                    Some(_) => {
                        return Err((
                            INVALID_PARAMS,
                            "tools/call arguments must be an object".into(),
                            None,
                        ));
                    }
                };
                let Some(result) = call_tool(&self.vault, name, &arguments) else {
                    return Err((INVALID_PARAMS, format!("unknown tool: {name}"), None));
                };
                Ok(tool_result(result))
            }
            "resources/list" => Ok(json!({ "resources": resource_definitions() })),
            "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).ok_or((
                    INVALID_PARAMS,
                    "resources/read requires params.uri".to_string(),
                    None,
                ))?;
                read_resource(&self.vault, uri)
            }
            other => Err((METHOD_NOT_FOUND, format!("method not found: {other}"), None)),
        }
    }
}

fn tool_result(result: CommandResult) -> Value {
    match result {
        Ok(output) => json!({
            "content": [{ "type": "text", "text": output.json.to_string() }],
            "structuredContent": output.json,
            "isError": false,
        }),
        Err(err) => {
            let mut result = json!({
                "content": [{ "type": "text", "text": err.message }],
                "isError": true,
            });
            if err.matched.is_some() {
                result["structuredContent"] = err.to_json();
            }
            result
        }
    }
}

fn read_resource(vault: &Vault, uri: &str) -> Result<Value, (i64, String, Option<Value>)> {
    let files: &[(&str, &str)] = match uri {
        NEXT_URI => &[("next.md", NEXT_URI)],
        GOALS_URI => &[("goals.md", GOALS_URI)],
        SCHEDULE_URI => &[("schedule.md", SCHEDULE_URI)],
        COACH_URI => &[
            ("coach.md", COACH_URI),
            ("preferences.md", "syntax://vault/preferences"),
            ("body.md", "syntax://vault/body"),
        ],
        _ => {
            return Err((
                RESOURCE_NOT_FOUND,
                format!("resource not found: {uri}"),
                Some(json!({ "uri": uri })),
            ));
        }
    };
    let mut contents = Vec::new();
    for (index, (name, content_uri)) in files.iter().enumerate() {
        match fs::read_to_string(vault.path(name)) {
            Ok(text) => contents.push(json!({
                "uri": content_uri,
                "mimeType": "text/markdown",
                "text": text,
            })),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if index == 0 {
                    return Err((
                        RESOURCE_NOT_FOUND,
                        format!("resource not found: {uri} ({name} does not exist)"),
                        Some(json!({ "uri": uri })),
                    ));
                }
            }
            Err(err) => {
                return Err((
                    -32603,
                    format!("{name}: {err}"),
                    Some(json!({ "uri": uri })),
                ));
            }
        }
    }
    Ok(json!({ "contents": contents }))
}

fn resource_definitions() -> Value {
    json!([
        {
            "uri": NEXT_URI,
            "name": "next",
            "title": "Next session plan",
            "description": "The planned next session, <vault>/next.md.",
            "mimeType": "text/markdown",
        },
        {
            "uri": GOALS_URI,
            "name": "goals",
            "title": "Goals",
            "description": "Athlete goals, <vault>/goals.md.",
            "mimeType": "text/markdown",
        },
        {
            "uri": SCHEDULE_URI,
            "name": "schedule",
            "title": "Training schedule",
            "description": "Date-indexed training calendar, <vault>/schedule.md.",
            "mimeType": "text/markdown",
        },
        {
            "uri": COACH_URI,
            "name": "coach",
            "title": "Coach notes",
            "description": "<vault>/coach.md, followed by preferences.md and body.md when present.",
            "mimeType": "text/markdown",
        },
    ])
}

/// JSON schemas of every tool, as returned by `tools/list`.
pub fn tool_definitions() -> Vec<Value> {
    crate::mcp_schema::tool_definitions()
}

type Args<'a> = &'a Map<String, Value>;

/// Runs a tool. `None` when the tool does not exist.
pub fn call_tool(vault: &Vault, name: &str, args: Args<'_>) -> Option<CommandResult> {
    crate::mcp_tools::call_tool(vault, name, args)
}
