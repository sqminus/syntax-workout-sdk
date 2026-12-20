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

use crate::commands::{
    self, CommandError, CommandResult, ExerciseAdd, GoalSet, NextSet, RoutineSet, ScheduleSet,
};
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

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// JSON schemas of every tool, as returned by `tools/list`.
pub fn tool_definitions() -> Vec<Value> {
    let exercise_name =
        json!({ "type": "string", "description": "Exercise name, matched case-insensitively." });
    let exercise_items = json!({
        "anyOf": [
            { "type": "string", "description": "`Name` or `Name | Target`" },
            {
                "type": "object",
                "properties": { "name": { "type": "string" }, "target": { "type": "string" } },
                "required": ["name"],
                "additionalProperties": false
            }
        ]
    });
    let goal_status =
        json!({ "type": "string", "enum": ["active", "completed", "paused", "archived"] });
    let schedule_id = json!({"type":"string","pattern":"^[A-Za-z0-9_-]{1,64}$","description":"Stable, case-sensitive session ID."});
    let schedule_status = json!({ "type": "string", "enum": ["planned", "completed", "skipped"] });
    let date = json!({ "type": "string", "description": "YYYY-MM-DD" });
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
            "description": "Vault exercise usage and custom metadata in exercises, plus the standard catalog in builtin_exercises.",
            "inputSchema": schema(json!({}), &[]),
        }),
        json!({
            "name": "syntax_exercises_add",
            "description": "Add (or with `update: true`, update) a custom exercise in exercises.json. Matches names and aliases against the standard and custom catalogs. Set force to override a standard name or alias match.",
            "inputSchema": schema(json!({
                "name": { "type": "string", "description": "Canonical exercise name." },
                "type": { "type": "string", "enum": ["compound", "isolation", "cardio", "timed"], "description": "Exercise kind." },
                "primary_muscles": { "type": "array", "minItems": 1, "items": { "type": "string" }, "description": "Primary muscles targeted." },
                "secondary_muscles": { "type": "array", "items": { "type": "string" }, "description": "Secondary muscles targeted." },
                "equipment": { "type": "array", "items": { "type": "string" }, "description": "Equipment used." },
                "update": { "type": "boolean", "description": "Allow updating an existing entry (preserves unknown keys)." },
                "force": { "type": "boolean", "description": "Allow a standard exercise name or alias match." },
                "instructions": { "type": "array", "items": { "type": "string" }, "description": "Ordered exercise instructions." },
                "base_exercise": { "type": "string", "description": "Name of the exercise this variation is based on." }
            }), &["name", "type", "primary_muscles"]),
        }),
        json!({
            "name": "syntax_exercises_remove",
            "description": "Remove a custom exercise from exercises.json by id or name. Preserves all other entries and unknown keys.",
            "inputSchema": schema(json!({
                "name": { "type": "string", "description": "Exercise id or name to remove." }
            }), &["name"]),
        }),
        json!({
            "name": "syntax_routine_list",
            "description": "List routines under programs/*.md with slug, title, exercises, and targets.",
            "inputSchema": schema(json!({}), &[]),
        }),
        json!({
            "name": "syntax_routine_show",
            "description": "Show one routine from programs/*.md by name or slug.",
            "inputSchema": schema(json!({
                "name": { "type": "string", "description": "Routine title or slug." }
            }), &["name"]),
        }),
        json!({
            "name": "syntax_routine_set",
            "description": "Create or update programs/<slug>.md atomically. Exercise names are normalized to the vault's canonical spelling; unseen names are listed in `warnings`.",
            "inputSchema": schema(json!({
                "title": { "type": "string", "description": "Routine title (slugified for the filename)." },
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
                },
                "targets": {
                    "type": "array",
                    "items": {
                        "anyOf": [
                            { "type": "string", "description": "`muscle:percent`, e.g. `chest:100`" },
                            {
                                "type": "object",
                                "properties": {
                                    "muscle": { "type": "string" },
                                    "percent": { "type": "integer", "minimum": 0 }
                                },
                                "required": ["muscle", "percent"],
                                "additionalProperties": false
                            }
                        ]
                    }
                }
            }), &["title", "exercises"]),
        }),
        json!({
            "name": "syntax_routine_remove",
            "description": "Delete a routine file under programs/*.md by name or slug.",
            "inputSchema": schema(json!({
                "name": { "type": "string", "description": "Routine title or slug." }
            }), &["name"]),
        }),
        json!({
            "name": "syntax_validate",
            "description": "Validate .workout.md files, next.md, programs/*.md, and exercises.json. `ok` is false when any file has errors.",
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
            "name": "syntax_goal_list",
            "description": "List goals from goals.md with id, title, status, target_date, target, current, and note. A missing goals.md is an empty list.",
            "inputSchema": schema(json!({ "status": goal_status }), &[]),
        }),
        json!({
            "name": "syntax_goal_show",
            "description": "Show one goal by id, slug, or title, plus the schedule.md entries that reference it.",
            "inputSchema": schema(json!({
                "id": { "type": "string", "description": "Goal id, slug, or title." }
            }), &["id"]),
        }),
        json!({
            "name": "syntax_goal_set",
            "description": "Create or update a goal in goals.md, matched by id (default: slug of the title). Omitted fields keep their value; an empty string clears an optional field.",
            "inputSchema": schema(json!({
                "title": { "type": "string" },
                "id": { "type": "string", "description": "Lowercase slug; defaults to the slug of the title." },
                "status": goal_status,
                "target_date": date,
                "target": { "type": "string", "description": "e.g. `Sub 1:15:00` or `100kg x 5`" },
                "current": { "type": "string", "description": "Current level, e.g. `85kg x 5`" },
                "note": { "type": "string", "description": "Free-form note; may span several lines." }
            }), &["title"]),
        }),
        json!({
            "name": "syntax_goal_remove",
            "description": "Remove a goal from goals.md by id, slug, or title. `removed` is false when nothing matched.",
            "inputSchema": schema(json!({
                "id": { "type": "string", "description": "Goal id, slug, or title." }
            }), &["id"]),
        }),
        json!({
            "name": "syntax_schedule_list",
            "description": "List schedule.md entries sorted by date, optionally within from..to (inclusive) and by status. Also returns `next_planned`, the first planned entry on or after today.",
            "inputSchema": schema(json!({
                "from": date,
                "to": date,
                "status": schedule_status
            }), &[]),
        }),
        json!({
            "name": "syntax_schedule_show",
            "description": "Show the schedule.md entry on one date.",
            "inputSchema": schema(json!({ "date": date }), &["date"]),
        }),
        json!({
            "name": "syntax_schedule_set",
            "description": "Create or update the schedule.md entry on one date (one entry per date). Title required on creation. New entries get an ID unless supplied. IDs are immutable. Use syntax_schedule_move to change dates. Omitted fields keep their value; empty strings clear routine, goal or note; `exercises` replaces the list. Exercise names are normalized to vault spellings; unknown names and unresolved routine/goal references are listed in `warnings`.",
            "inputSchema": schema(json!({
                "date": date,
                "id": schedule_id,
                "start": {"type":"string","pattern":"^([01][0-9]|2[0-3]):[0-5][0-9]$","description":"Local HH:MM"},
                "duration": {"type":"integer","minimum":1,"maximum":1440,"description":"Elapsed minutes"},
                "title": { "type": "string" },
                "routine": { "type": "string", "description": "programs/*.md slug or title." },
                "goal": { "type": "string", "description": "goals.md id." },
                "status": schedule_status,
                "note": { "type": "string" },
                "exercises": { "type": "array", "items": exercise_items }
            }), &["date"]),
        }),
        json!({
            "name": "syntax_schedule_move",
            "description": "Move an existing session by ID to an unoccupied date, preserving all fields.",
            "inputSchema": schema(json!({"id":schedule_id,"date":date}), &["id","date"]),
        }),
        json!({
            "name": "syntax_schedule_remove",
            "description": "Remove the schedule.md entry on one date. `removed` is false when there was none.",
            "inputSchema": schema(json!({ "date": date }), &["date"]),
        }),
        json!({
            "name": "syntax_coach_show",
            "description": "Read coach.md, plus preferences.md and body.md when present.",
            "inputSchema": schema(json!({}), &[]),
        }),
    ]
}

type Args<'a> = &'a Map<String, Value>;

fn check_keys(args: Args<'_>, allowed: &[&str]) -> Result<(), CommandError> {
    for key in args.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(CommandError::input(format!("unknown argument `{key}`")));
        }
    }
    Ok(())
}

fn opt_str(args: Args<'_>, key: &str) -> Result<Option<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(CommandError::input(format!("`{key}` must be a string"))),
    }
}

fn opt_uint(args: Args<'_>, key: &str) -> Result<Option<u64>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| CommandError::input(format!("`{key}` must be a non-negative integer"))),
    }
}

fn opt_bool(args: Args<'_>, key: &str) -> Result<bool, CommandError> {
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

fn opt_string_array(args: Args<'_>, key: &str) -> Result<Vec<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| CommandError::input(format!("`{key}` items must be strings")))
            })
            .collect(),
        Some(_) => Err(CommandError::input(format!(
            "`{key}` must be an array of strings"
        ))),
    }
}

fn target_specs(args: Args<'_>, key: &str) -> Result<Vec<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(spec) => Ok(spec.clone()),
                Value::Object(object) => {
                    check_keys(object, &["muscle", "percent"])?;
                    let muscle = opt_str(object, "muscle")?
                        .ok_or_else(|| CommandError::input("target object requires `muscle`"))?;
                    let percent = opt_uint(object, "percent")?
                        .ok_or_else(|| CommandError::input("target object requires `percent`"))?;
                    Ok(format!("{muscle}: {percent}"))
                }
                _ => Err(CommandError::input(
                    "each target must be a `muscle:percent` string or {muscle, percent}",
                )),
            })
            .collect(),
        Some(_) => Err(CommandError::input(format!("`{key}` must be an array"))),
    }
}

/// Runs a tool. `None` when the tool does not exist.
pub fn call_tool(vault: &Vault, name: &str, args: Args<'_>) -> Option<CommandResult> {
    let run = || -> CommandResult {
        match name {
            "syntax_summary" => {
                check_keys(args, &["days"])?;
                let days =
                    opt_uint(args, "days")?.map(|days| u32::try_from(days).unwrap_or(u32::MAX));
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
            "syntax_exercises_add" => {
                check_keys(
                    args,
                    &[
                        "name",
                        "type",
                        "primary_muscles",
                        "secondary_muscles",
                        "equipment",
                        "update",
                        "force",
                        "instructions",
                        "base_exercise",
                    ],
                )?;
                let name = opt_str(args, "name")?
                    .ok_or_else(|| CommandError::input("`name` is required"))?;
                let exercise_type = opt_str(args, "type")?
                    .ok_or_else(|| CommandError::input("`type` is required"))?;
                let primary_muscles = opt_string_array(args, "primary_muscles")?;
                if primary_muscles.is_empty() {
                    return Err(CommandError::input(
                        "`primary_muscles` must be a non-empty array of strings",
                    ));
                }
                commands::exercises_add(
                    vault,
                    ExerciseAdd {
                        name,
                        exercise_type,
                        primary_muscles,
                        secondary_muscles: opt_string_array(args, "secondary_muscles")?,
                        equipment: opt_string_array(args, "equipment")?,
                        update: opt_bool(args, "update")?,
                        force: opt_bool(args, "force")?,
                        instructions: opt_string_array(args, "instructions")?,
                        base_exercise: opt_str(args, "base_exercise")?,
                    },
                )
            }
            "syntax_exercises_remove" => {
                check_keys(args, &["name"])?;
                let name = opt_str(args, "name")?
                    .ok_or_else(|| CommandError::input("`name` is required"))?;
                commands::exercises_rm(vault, &name)
            }
            "syntax_routine_list" => {
                check_keys(args, &[])?;
                commands::routine_list(vault)
            }
            "syntax_routine_show" => {
                check_keys(args, &["name"])?;
                let name = opt_str(args, "name")?
                    .ok_or_else(|| CommandError::input("`name` is required"))?;
                commands::routine_show(vault, &name)
            }
            "syntax_routine_set" => {
                check_keys(args, &["title", "exercises", "targets"])?;
                let title = opt_str(args, "title")?
                    .ok_or_else(|| CommandError::input("`title` is required"))?;
                commands::routine_set(
                    vault,
                    RoutineSet {
                        title,
                        exercises: exercise_specs(args.get("exercises"))?,
                        targets: target_specs(args, "targets")?,
                    },
                )
            }
            "syntax_routine_remove" => {
                check_keys(args, &["name"])?;
                let name = opt_str(args, "name")?
                    .ok_or_else(|| CommandError::input("`name` is required"))?;
                commands::routine_rm(vault, &name)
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
            "syntax_goal_list" => {
                check_keys(args, &["status"])?;
                commands::goal_list(vault, opt_str(args, "status")?.as_deref())
            }
            "syntax_goal_show" => {
                check_keys(args, &["id"])?;
                let id =
                    opt_str(args, "id")?.ok_or_else(|| CommandError::input("`id` is required"))?;
                commands::goal_show(vault, &id)
            }
            "syntax_goal_set" => {
                check_keys(
                    args,
                    &[
                        "title",
                        "id",
                        "status",
                        "target_date",
                        "target",
                        "current",
                        "note",
                    ],
                )?;
                let title = opt_str(args, "title")?
                    .ok_or_else(|| CommandError::input("`title` is required"))?;
                commands::goal_set(
                    vault,
                    GoalSet {
                        title,
                        id: opt_str(args, "id")?,
                        status: opt_str(args, "status")?,
                        target_date: opt_str(args, "target_date")?,
                        target: opt_str(args, "target")?,
                        current: opt_str(args, "current")?,
                        note: opt_str(args, "note")?,
                    },
                )
            }
            "syntax_goal_remove" => {
                check_keys(args, &["id"])?;
                let id =
                    opt_str(args, "id")?.ok_or_else(|| CommandError::input("`id` is required"))?;
                commands::goal_rm(vault, &id)
            }
            "syntax_schedule_list" => {
                check_keys(args, &["from", "to", "status"])?;
                commands::schedule_list(
                    vault,
                    opt_str(args, "from")?.as_deref(),
                    opt_str(args, "to")?.as_deref(),
                    opt_str(args, "status")?.as_deref(),
                )
            }
            "syntax_schedule_show" => {
                check_keys(args, &["date"])?;
                let date = opt_str(args, "date")?
                    .ok_or_else(|| CommandError::input("`date` is required"))?;
                commands::schedule_show(vault, &date)
            }
            "syntax_schedule_set" => {
                check_keys(
                    args,
                    &[
                        "date",
                        "id",
                        "start",
                        "duration",
                        "title",
                        "routine",
                        "goal",
                        "status",
                        "note",
                        "exercises",
                    ],
                )?;
                let date = opt_str(args, "date")?
                    .ok_or_else(|| CommandError::input("`date` is required"))?;
                for key in ["id", "start", "duration", "title"] {
                    if args.get(key).is_some_and(Value::is_null) {
                        return Err(CommandError::input(format!("`{key}` cannot be null")));
                    }
                }
                let title = opt_str(args, "title")?;
                let exercises = match args.get("exercises") {
                    None | Some(Value::Null) => Vec::new(),
                    value => exercise_specs(value)?,
                };
                commands::schedule_set(
                    vault,
                    ScheduleSet {
                        date,
                        title,
                        id: opt_str(args, "id")?,
                        generate_id: true,
                        start: opt_str(args, "start")?,
                        duration: opt_uint(args, "duration")?
                            .map(|v| {
                                u32::try_from(v)
                                    .map_err(|_| CommandError::input("duration out of range"))
                            })
                            .transpose()?,
                        routine: opt_str(args, "routine")?,
                        goal: opt_str(args, "goal")?,
                        status: opt_str(args, "status")?,
                        note: opt_str(args, "note")?,
                        exercises,
                    },
                )
            }
            "syntax_schedule_move" => {
                check_keys(args, &["id", "date"])?;
                let id =
                    opt_str(args, "id")?.ok_or_else(|| CommandError::input("`id` is required"))?;
                let date = opt_str(args, "date")?
                    .ok_or_else(|| CommandError::input("`date` is required"))?;
                commands::schedule_move(vault, &id, &date)
            }
            "syntax_schedule_remove" => {
                check_keys(args, &["date"])?;
                let date = opt_str(args, "date")?
                    .ok_or_else(|| CommandError::input("`date` is required"))?;
                commands::schedule_rm(vault, &date)
            }
            _ => unreachable!(),
        }
    };
    let known = tool_definitions()
        .iter()
        .any(|tool| tool["name"].as_str() == Some(name));
    known.then(run)
}
