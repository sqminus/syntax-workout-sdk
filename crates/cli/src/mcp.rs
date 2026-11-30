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
use std::path::{Component, Path};

use serde_json::{Map, Value, json};

use crate::commands::{self, CommandError, CommandResult, NextSet};
use crate::vault::Vault;

pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const RESOURCE_NOT_FOUND: i64 = -32002;

pub const NEXT_URI: &str = "syntax://vault/next";
pub const COACH_URI: &str = "syntax://vault/coach";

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

pub struct Server {
    vault: Vault,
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
            Err(err) => Some(error(Value::Null, PARSE_ERROR, format!("parse error: {err}"))),
        }
    }

    /// Handles one JSON-RPC message.
    pub fn handle(&mut self, message: Value) -> Option<Value> {
        let Value::Object(object) = message else {
            return Some(error(Value::Null, INVALID_REQUEST, "request must be an object"));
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
            // A response from the client (we never send requests) or junk.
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
            // Notifications never get a response.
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

    fn dispatch(&mut self, method: &str, params: &Value) -> Result<Value, (i64, String, Option<Value>)> {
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
                    "instructions": "Tools read a Syntax workout vault (workouts/*.workout.md, programs/, next.md, coach.md). \
Weights are kilograms; e1RM is Epley w*(1+r/30); warmup sets are excluded. \
Use syntax_next_set to plan the next session; exercise names are matched case-insensitively against vault history.",
                }))
            }
            "ping" => Ok(json!({})),
            "notifications/initialized" => {
                self.initialized = true;
                Ok(json!({}))
            }
            "tools/list" => Ok(json!({ "tools": tool_definitions() })),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or((INVALID_PARAMS, "tools/call requires params.name".to_string(), None))?;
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
                let uri = params
                    .get("uri")
                    .and_then(Value::as_str)
                    .ok_or((INVALID_PARAMS, "resources/read requires params.uri".to_string(), None))?;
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
        Err(err) => json!({
            "content": [{ "type": "text", "text": err.message }],
            "isError": true,
        }),
    }
}

fn read_resource(vault: &Vault, uri: &str) -> Result<Value, (i64, String, Option<Value>)> {
    let files: &[(&str, &str)] = match uri {
        NEXT_URI => &[("next.md", NEXT_URI)],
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
                return Err((-32603, format!("{name}: {err}"), Some(json!({ "uri": uri }))));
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
            "uri": COACH_URI,
            "name": "coach",
            "title": "Coach notes",
            "description": "<vault>/coach.md, followed by preferences.md and body.md when present.",
            "mimeType": "text/markdown",
        },
    ])
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

pub fn tool_definitions() -> Vec<Value> {
    let exercise_name = json!({ "type": "string", "description": "Exercise name, matched case-insensitively." });
    vec![
        json!({
            "name": "syntax_summary",
            "description": "Workout count, working sets, volume (kg), latest workout date, distinct exercises, and whether next.md / coach.md exist.",
            "inputSchema": schema(json!({
                "days": { "type": "integer", "minimum": 1, "description": "Only workouts in the last N days, including today." }
            }), &[]),
        }),
        json!({
            "name": "syntax_history",
            "description": "Recent workouts, or with `exercise` the per-session set history of one exercise with Epley e1RM.",
            "inputSchema": schema(json!({
                "exercise": exercise_name,
                "limit": { "type": "integer", "minimum": 1, "description": "Maximum workouts or sessions (default 10)." }
            }), &[]),
        }),
        json!({
            "name": "syntax_pr",
            "description": "Personal records per exercise: best weight, best e1RM, best volume set, and the date of each.",
            "inputSchema": schema(json!({ "exercise": exercise_name }), &[]),
        }),
        json!({
            "name": "syntax_exercises",
            "description": "Deduplicated canonical exercise names from workouts and programs, with session counts and last performed date.",
            "inputSchema": schema(json!({}), &[]),
        }),
        json!({
            "name": "syntax_validate",
            "description": "Validate .workout.md files, next.md, and programs/*.md. `ok` is false when any file has errors.",
            "inputSchema": schema(json!({
                "path": { "type": "string", "description": "File or folder relative to the vault root (default: whole vault)." },
                "strict": { "type": "boolean", "description": "Treat warnings as failures." }
            }), &[]),
        }),
        json!({
            "name": "syntax_next_show",
            "description": "Read the planned next session from next.md.",
            "inputSchema": schema(json!({}), &[]),
        }),
        json!({
            "name": "syntax_next_set",
            "description": "Write next.md atomically. Exercise names are normalized to the vault's canonical spelling; names never seen before are listed in `warnings`.",
            "inputSchema": schema(json!({
                "title": { "type": "string" },
                "note": { "type": "string" },
                "scheduled": { "type": "string", "description": "YYYY-MM-DD" },
                "exercises": {
                    "type": "array",
                    "minItems": 1,
                    "items": {
                        "anyOf": [
                            { "type": "string", "description": "`Name` or `Name | Target`" },
                            {
                                "type": "object",
                                "properties": { "name": { "type": "string" }, "target": { "type": "string" } },
                                "required": ["name"],
                                "additionalProperties": false
                            }
                        ]
                    }
                }
            }), &["title", "exercises"]),
        }),
        json!({
            "name": "syntax_next_clear",
            "description": "Delete next.md. `cleared` is false when there was nothing to delete.",
            "inputSchema": schema(json!({}), &[]),
        }),
        json!({
            "name": "syntax_coach_show",
            "description": "Read coach.md, plus preferences.md and body.md when present.",
            "inputSchema": schema(json!({}), &[]),
        }),
    ]
}

type Args<'a> = &'a Map<String, Value>;

fn check_keys(args: Args, allowed: &[&str]) -> Result<(), CommandError> {
    for key in args.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(CommandError::input(format!("unknown argument `{key}`")));
        }
    }
    Ok(())
}

fn opt_str(args: Args, key: &str) -> Result<Option<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(CommandError::input(format!("`{key}` must be a string"))),
    }
}

fn opt_uint(args: Args, key: &str) -> Result<Option<u64>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| CommandError::input(format!("`{key}` must be a non-negative integer"))),
    }
}

fn opt_bool(args: Args, key: &str) -> Result<bool, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(CommandError::input(format!("`{key}` must be a boolean"))),
    }
}

/// A vault-relative path that cannot climb out of the vault.
fn vault_relative(vault: &Vault, rel: &str) -> Result<std::path::PathBuf, CommandError> {
    let path = Path::new(rel);
    let escapes = path
        .components()
        .any(|part| !matches!(part, Component::Normal(_) | Component::CurDir));
    if escapes {
        return Err(CommandError::input(
            "`path` must be relative to the vault and must not contain `..`",
        ));
    }
    Ok(vault.root.join(path))
}

fn exercise_specs(value: Option<&Value>) -> Result<Vec<String>, CommandError> {
    let Some(Value::Array(items)) = value else {
        return Err(CommandError::input("`exercises` must be a non-empty array"));
    };
    items
        .iter()
        .map(|item| match item {
            Value::String(spec) => Ok(spec.clone()),
            Value::Object(object) => {
                check_keys(object, &["name", "target"])?;
                let name = opt_str(object, "name")?
                    .ok_or_else(|| CommandError::input("exercise object requires `name`"))?;
                if name.contains('|') {
                    return Err(CommandError::input("exercise name must not contain `|`"));
                }
                Ok(match opt_str(object, "target")? {
                    Some(target) => format!("{name} | {target}"),
                    None => name,
                })
            }
            _ => Err(CommandError::input(
                "each exercise must be a string or {name, target}",
            )),
        })
        .collect()
}

/// Runs a tool. `None` when the tool does not exist.
pub fn call_tool(vault: &Vault, name: &str, args: Args) -> Option<CommandResult> {
    let run = || -> CommandResult {
        match name {
            "syntax_summary" => {
                check_keys(args, &["days"])?;
                let days = opt_uint(args, "days")?
                    .map(|days| u32::try_from(days).unwrap_or(u32::MAX));
                commands::summary(vault, days)
            }
            "syntax_history" => {
                check_keys(args, &["exercise", "limit"])?;
                let limit = opt_uint(args, "limit")?.map(|limit| limit as usize);
                commands::history(vault, opt_str(args, "exercise")?.as_deref(), limit)
            }
            "syntax_pr" => {
                check_keys(args, &["exercise"])?;
                commands::pr(vault, opt_str(args, "exercise")?.as_deref())
            }
            "syntax_exercises" => {
                check_keys(args, &[])?;
                commands::exercises(vault)
            }
            "syntax_validate" => {
                check_keys(args, &["path", "strict"])?;
                let path = match opt_str(args, "path")? {
                    Some(rel) => Some(vault_relative(vault, &rel)?),
                    None => None,
                };
                commands::validate(vault, path.as_deref(), opt_bool(args, "strict")?)
            }
            "syntax_next_show" => {
                check_keys(args, &[])?;
                commands::next_show(vault)
            }
            "syntax_next_set" => {
                check_keys(args, &["title", "note", "scheduled", "exercises"])?;
                let title = opt_str(args, "title")?
                    .ok_or_else(|| CommandError::input("`title` is required"))?;
                commands::next_set(
                    vault,
                    NextSet {
                        title,
                        note: opt_str(args, "note")?,
                        scheduled: opt_str(args, "scheduled")?,
                        exercises: exercise_specs(args.get("exercises"))?,
                    },
                )
            }
            "syntax_next_clear" => {
                check_keys(args, &[])?;
                commands::next_clear(vault)
            }
            "syntax_coach_show" => {
                check_keys(args, &[])?;
                commands::coach_show(vault)
            }
            _ => unreachable!(),
        }
    };
    let known = tool_definitions()
        .iter()
        .any(|tool| tool["name"].as_str() == Some(name));
    known.then(run)
}
