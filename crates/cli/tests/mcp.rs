//! JSON-RPC tests for `syntax mcp` over stdio.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use common::*;
use serde_json::{Value, json};

/// A live `syntax mcp` process driven one line at a time.
struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: i64,
}

impl Client {
    fn start(vault: &Path) -> Self {
        let mut child = bin()
            .arg("mcp")
            .arg("--vault")
            .arg(vault)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next_id: 0,
        }
    }

    fn send_raw(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line).unwrap();
        assert!(read > 0, "server closed stdout");
        assert!(line.ends_with('\n'));
        assert_eq!(line.trim_end().lines().count(), 1, "one message per line");
        serde_json::from_str(&line).unwrap()
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        self.send_raw(&message.to_string());
        let response = self.read();
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], id);
        response
    }

    fn notify(&mut self, method: &str) {
        self.send_raw(&json!({ "jsonrpc": "2.0", "method": method }).to_string());
    }

    fn initialize(&mut self) -> Value {
        let response = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" },
            }),
        );
        self.notify("notifications/initialized");
        response
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let response = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert!(response.get("error").is_none(), "{response}");
        response["result"].clone()
    }

    /// Closes stdin and returns every remaining output line.
    fn finish(mut self) -> (Vec<Value>, i32) {
        drop(self.stdin.take());
        let mut rest = Vec::new();
        for line in (&mut self.stdout).lines() {
            rest.push(serde_json::from_str(&line.unwrap()).unwrap());
        }
        let status = self.child.wait().unwrap();
        (rest, status.code().unwrap_or(-1))
    }
}

fn structured(result: &Value) -> Value {
    assert_eq!(result["isError"], false, "{result}");
    let text = result["content"][0]["text"].as_str().unwrap();
    let from_text: Value = serde_json::from_str(text).unwrap();
    assert_eq!(from_text, result["structuredContent"]);
    result["structuredContent"].clone()
}

fn tool_error(result: &Value) -> String {
    assert_eq!(result["isError"], true, "{result}");
    result["content"][0]["text"].as_str().unwrap().to_string()
}

// ------------------------------------------------------------- lifecycle

#[test]
fn initialize_negotiates_version_and_declares_capabilities() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    let response = client.initialize();
    let result = &response["result"];
    assert_eq!(result["protocolVersion"], "2025-06-18");
    assert_eq!(result["serverInfo"]["name"], "syntax");
    assert_eq!(result["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(result["capabilities"]["tools"].is_object());
    assert!(result["capabilities"]["resources"].is_object());

    let old = client.request("initialize", json!({ "protocolVersion": "2024-11-05" }));
    assert_eq!(old["result"]["protocolVersion"], "2024-11-05");
    let future = client.request("initialize", json!({ "protocolVersion": "2099-01-01" }));
    assert_eq!(future["result"]["protocolVersion"], "2025-06-18");

    let ping = client.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    // Notifications produce no output: the next line answers the ping.
    client.notify("notifications/initialized");
    client.notify("notifications/cancelled");
    let ping = client.request("ping", Value::Null);
    assert_eq!(ping["result"], json!({}));

    let (rest, code) = client.finish();
    assert!(rest.is_empty(), "{rest:?}");
    assert_eq!(code, 0);
}

#[test]
fn tools_and_resources_are_listed() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    client.initialize();
    let tools = client.request("tools/list", json!({}))["result"]["tools"].clone();
    let names: Vec<_> = tools
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "syntax_summary",
            "syntax_history",
            "syntax_pr",
            "syntax_exercises",
            "syntax_exercises_add",
            "syntax_exercises_remove",
            "syntax_routine_list",
            "syntax_routine_show",
            "syntax_routine_set",
            "syntax_routine_remove",
            "syntax_validate",
            "syntax_next_show",
            "syntax_next_set",
            "syntax_next_clear",
            "syntax_goal_list",
            "syntax_goal_show",
            "syntax_goal_set",
            "syntax_goal_remove",
            "syntax_schedule_list",
            "syntax_schedule_show",
            "syntax_schedule_set",
            "syntax_schedule_move",
            "syntax_schedule_remove",
            "syntax_coach_show",
        ]
    );
    for tool in tools.as_array().unwrap() {
        assert!(!tool["description"].as_str().unwrap().is_empty());
        assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
    }
    let next_set = &tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "syntax_next_set")
        .unwrap()["inputSchema"];
    assert_eq!(next_set["required"], json!(["title", "exercises"]));

    let resources = client.request("resources/list", json!({}))["result"]["resources"].clone();
    let uris: Vec<_> = resources
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        uris,
        [
            "syntax://vault/next",
            "syntax://vault/goals",
            "syntax://vault/schedule",
            "syntax://vault/coach"
        ]
    );
}

// ------------------------------------------------------------- tools

#[test]
fn read_tools_match_cli_json() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    client.initialize();

    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        ("syntax_summary", json!({}), vec!["summary"]),
        (
            "syntax_summary",
            json!({ "days": 7 }),
            vec!["summary", "--days", "7"],
        ),
        (
            "syntax_history",
            json!({ "limit": 2 }),
            vec!["history", "--limit", "2"],
        ),
        (
            "syntax_history",
            json!({ "exercise": "bench press" }),
            vec!["history", "--exercise", "bench press"],
        ),
        ("syntax_pr", json!({}), vec!["pr"]),
        (
            "syntax_pr",
            json!({ "exercise": "OVERHEAD PRESS" }),
            vec!["pr", "--exercise", "OVERHEAD PRESS"],
        ),
        ("syntax_exercises", json!({}), vec!["exercises"]),
        ("syntax_coach_show", json!({}), vec!["coach", "show"]),
        ("syntax_next_show", json!({}), vec!["next", "show"]),
    ];
    for (tool, arguments, cli) in cases {
        let from_mcp = structured(&client.call(tool, arguments.clone()));
        let mut args = cli.clone();
        args.push("--json");
        let from_cli = run(&vault.root, &args).json();
        assert_eq!(from_mcp, from_cli, "{tool} {arguments}");
    }

    let summary = structured(&client.call("syntax_summary", json!({})));
    assert_eq!(summary["workout_count"], 3);
    let pr = structured(&client.call("syntax_pr", json!({ "exercise": "bench press" })));
    assert_eq!(pr["records"][0]["best_weight"]["date"], "2026-10-01");
}

#[test]
fn validate_tool_reports_and_confines_paths_to_the_vault() {
    let vault = TempVault::sample();
    vault.write("workouts/bad.workout.md", "");
    let mut client = Client::start(&vault.root);
    client.initialize();

    let all = structured(&client.call("syntax_validate", json!({})));
    assert_eq!(all["ok"], false);
    assert_eq!(all["error_count"], 1);

    let one = structured(&client.call(
        "syntax_validate",
        json!({ "path": "workouts/2026-11-20_090000.workout.md" }),
    ));
    assert_eq!(one["ok"], true);
    assert_eq!(one["file_count"], 1);

    let programs = structured(&client.call(
        "syntax_validate",
        json!({ "path": "programs", "strict": true }),
    ));
    assert_eq!(programs["ok"], true);
    assert_eq!(programs["files"][0]["kind"], "program");

    for path in ["../etc", "/etc/passwd", "workouts/../../x"] {
        let message = tool_error(&client.call("syntax_validate", json!({ "path": path })));
        assert!(message.contains("relative"), "{path}: {message}");
    }
    let missing = tool_error(&client.call("syntax_validate", json!({ "path": "nope.md" })));
    assert!(missing.contains("no such file"));
}

#[test]
fn next_set_show_clear_round_trip_with_resources() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    client.initialize();

    let missing = client.request("resources/read", json!({ "uri": "syntax://vault/next" }));
    assert_eq!(missing["error"]["code"], -32002);
    assert_eq!(missing["error"]["data"]["uri"], "syntax://vault/next");

    let set = structured(&client.call(
        "syntax_next_set",
        json!({
            "title": "Push C",
            "scheduled": "2026-12-02",
            "exercises": [
                "BENCH PRESS | 5x5",
                { "name": "overhead press", "target": "3x8" },
                { "name": "Landmine Press" },
            ],
        }),
    ));
    let expected = "# Push C\n\nscheduled: 2026-12-02\n\n## Exercises\n- Bench Press | 5x5\n- Overhead Press | 3x8\n- Landmine Press\n";
    assert_eq!(set["markdown"], expected);
    assert_eq!(set["new_exercises"], json!(["Landmine Press"]));
    assert_eq!(set["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(vault.read("next.md"), expected);

    let read = client.request("resources/read", json!({ "uri": "syntax://vault/next" }));
    let contents = &read["result"]["contents"];
    assert_eq!(contents[0]["uri"], "syntax://vault/next");
    assert_eq!(contents[0]["mimeType"], "text/markdown");
    assert_eq!(contents[0]["text"], expected);

    let shown = structured(&client.call("syntax_next_show", json!({})));
    assert_eq!(shown["title"], "Push C");
    assert_eq!(
        shown["exercises"][1],
        json!({ "name": "Overhead Press", "target": "3x8" })
    );

    let cleared = structured(&client.call("syntax_next_clear", json!({})));
    assert_eq!(cleared["cleared"], true);
    assert!(!vault.exists("next.md"));
    let again = structured(&client.call("syntax_next_clear", json!({})));
    assert_eq!(again["cleared"], false);
}

#[test]
fn next_set_tool_validates_arguments() {
    let vault = TempVault::sample();
    vault.write("next.md", "# Keep\n\n## Exercises\n- Squat\n");
    let mut client = Client::start(&vault.root);
    client.initialize();
    let cases = [
        (json!({ "exercises": ["Squat"] }), "title"),
        (json!({ "title": "T" }), "exercises"),
        (json!({ "title": "T", "exercises": [] }), "exercise"),
        (json!({ "title": "T", "exercises": "Squat" }), "exercises"),
        (json!({ "title": "T", "exercises": [42] }), "string"),
        (
            json!({ "title": "T", "exercises": [{ "target": "5x5" }] }),
            "name",
        ),
        (
            json!({ "title": "T", "exercises": [{ "name": "a|b" }] }),
            "|",
        ),
        (
            json!({ "title": "T", "exercises": [{ "name": "a", "sets": 3 }] }),
            "sets",
        ),
        (
            json!({ "title": "T", "note": "two\nlines", "exercises": ["Squat"] }),
            "single line",
        ),
        (
            json!({ "title": "T", "scheduled": "12/01/2026", "exercises": ["Squat"] }),
            "YYYY-MM-DD",
        ),
        (json!({ "title": 5, "exercises": ["Squat"] }), "string"),
        (
            json!({ "title": "T", "exercises": ["Squat"], "vault": "/tmp" }),
            "vault",
        ),
    ];
    for (arguments, needle) in cases {
        let message = tool_error(&client.call("syntax_next_set", arguments.clone()));
        assert!(message.contains(needle), "{arguments}: {message}");
    }
    assert_eq!(vault.read("next.md"), "# Keep\n\n## Exercises\n- Squat\n");
}

#[test]
fn tool_errors_are_results_not_protocol_errors() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    client.initialize();
    let message = tool_error(&client.call("syntax_history", json!({ "exercise": "Snatch" })));
    assert!(message.contains("Snatch"));
    let message = tool_error(&client.call("syntax_summary", json!({ "days": -1 })));
    assert!(message.contains("days"));
    let message = tool_error(&client.call("syntax_summary", json!({ "days": 0 })));
    assert!(message.contains("days"));
    let message = tool_error(&client.call("syntax_exercises", json!({ "extra": 1 })));
    assert!(message.contains("extra"));
}

#[test]
fn coach_resource_includes_body_and_preferences() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    client.initialize();
    let read = client.request("resources/read", json!({ "uri": "syntax://vault/coach" }));
    let contents = read["result"]["contents"].as_array().unwrap().clone();
    let uris: Vec<_> = contents
        .iter()
        .map(|c| c["uri"].as_str().unwrap())
        .collect();
    assert_eq!(uris, ["syntax://vault/coach", "syntax://vault/body"]);
    assert_eq!(contents[0]["text"], "# Coach\n\nFocus on bench.\n");

    let unknown = client.request("resources/read", json!({ "uri": "syntax://vault/secrets" }));
    assert_eq!(unknown["error"]["code"], -32002);

    let empty = TempVault::empty();
    let mut client = Client::start(&empty.root);
    client.initialize();
    let missing = client.request("resources/read", json!({ "uri": "syntax://vault/coach" }));
    assert_eq!(missing["error"]["code"], -32002);
}

// ------------------------------------------------------------- protocol errors

#[test]
fn json_rpc_errors() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    client.initialize();

    client.send_raw("{not json");
    let parse = client.read();
    assert_eq!(parse["error"]["code"], -32700);
    assert_eq!(parse["id"], Value::Null);

    client.send_raw(r#"{"id":7,"method":"ping"}"#);
    let no_version = client.read();
    assert_eq!(no_version["error"]["code"], -32600);
    assert_eq!(no_version["id"], 7);

    client.send_raw(r#"{"jsonrpc":"2.0","id":{"x":1},"method":"ping"}"#);
    let bad_id = client.read();
    assert_eq!(bad_id["error"]["code"], -32600);
    assert_eq!(bad_id["id"], Value::Null);

    client.send_raw(r#"{"jsonrpc":"2.0","id":"s1","method":5}"#);
    let bad_method = client.read();
    assert_eq!(bad_method["error"]["code"], -32600);
    assert_eq!(bad_method["id"], "s1");

    client.send_raw("42");
    assert_eq!(client.read()["error"]["code"], -32600);

    let unknown = client.request("tools/frobnicate", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);

    let unknown_tool = client.request("tools/call", json!({ "name": "rm_rf", "arguments": {} }));
    assert_eq!(unknown_tool["error"]["code"], -32602);

    let no_name = client.request("tools/call", json!({}));
    assert_eq!(no_name["error"]["code"], -32602);

    let bad_args = client.request(
        "tools/call",
        json!({ "name": "syntax_pr", "arguments": [1] }),
    );
    assert_eq!(bad_args["error"]["code"], -32602);

    let no_uri = client.request("resources/read", json!({}));
    assert_eq!(no_uri["error"]["code"], -32602);

    // Unknown notifications and client responses are ignored silently.
    client.send_raw(r#"{"jsonrpc":"2.0","method":"notifications/whatever"}"#);
    client.send_raw(r#"{"jsonrpc":"2.0","id":99,"result":{}}"#);
    client.send_raw("");
    client.send_raw("   ");
    let ping = client.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    let (rest, code) = client.finish();
    assert!(rest.is_empty(), "{rest:?}");
    assert_eq!(code, 0);
}

#[test]
fn batches_are_answered_as_arrays() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    client.send_raw(
        &json!([
            { "jsonrpc": "2.0", "id": 1, "method": "ping" },
            { "jsonrpc": "2.0", "method": "notifications/initialized" },
            { "jsonrpc": "2.0", "id": 2, "method": "nope" },
        ])
        .to_string(),
    );
    let batch = client.read();
    let items = batch.as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], 1);
    assert_eq!(items[1]["error"]["code"], -32601);

    client.send_raw("[]");
    assert_eq!(client.read()["error"]["code"], -32600);

    // A batch of only notifications has no response at all.
    client.send_raw(r#"[{"jsonrpc":"2.0","method":"notifications/initialized"}]"#);
    let (rest, _) = client.finish();
    assert!(rest.is_empty(), "{rest:?}");
}

#[test]
fn piped_session_processes_every_line_then_exits() {
    let vault = TempVault::sample();
    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "syntax_exercises" } }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n");
    let mut child = bin()
        .args(["mcp", "--vault"])
        .arg(&vault.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // No trailing newline on the last message.
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    let lines: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let ids: Vec<_> = lines.iter().map(|line| line["id"].clone()).collect();
    assert_eq!(ids, [json!(1), json!(2), json!(3)]);
    assert_eq!(lines[0]["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(lines[1]["result"]["structuredContent"]["count"], 5);
}

#[test]
fn mcp_uses_syntax_vault_env() {
    let vault = TempVault::sample();
    let mut child = bin()
        .arg("mcp")
        .env("SYNTAX_VAULT", &vault.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "syntax_summary", "arguments": {} } });
    writeln!(child.stdin.take().unwrap(), "{request}").unwrap();
    let output = child.wait_with_output().unwrap();
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["result"]["structuredContent"]["workout_count"], 3);
}

#[test]
fn mcp_rejects_extra_arguments() {
    let out = run_plain(&["mcp", "extra"]);
    assert_eq!(out.code, 2);
    let out = run_plain(&["mcp", "--days", "3"]);
    assert_eq!(out.code, 2);
}

#[test]
fn exercises_and_routine_tools_round_trip() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    client.initialize();

    // Add custom exercise via MCP.
    let added = structured(&client.call(
        "syntax_exercises_add",
        json!({
            "name": "Cable Woodchop",
            "type": "isolation",
            "primary_muscles": ["core"],
            "equipment": ["cable"],
            "force": true,
            "instructions": ["Brace.", "Rotate through the upper back."],
            "base_exercise": "Banded Woodchop",
        }),
    ));
    assert_eq!(added["exercise"]["id"], "cable-woodchop");
    assert_eq!(added["exercise"]["baseExercise"], "Banded Woodchop");
    assert_eq!(
        added["exercise"]["instructions"],
        json!(["Brace.", "Rotate through the upper back."])
    );
    assert_eq!(added["updated"], false);

    // Duplicate without update returns tool error.
    let duplicate = client.call(
        "syntax_exercises_add",
        json!({
            "name": "cable woodchop",
            "type": "isolation",
            "primary_muscles": ["core"],
        }),
    );
    assert!(tool_error(&duplicate).contains("Cable Woodchop"));
    assert_eq!(duplicate["structuredContent"]["matched"], "Cable Woodchop");

    // Update with update: true succeeds.
    let updated = structured(&client.call(
        "syntax_exercises_add",
        json!({
            "name": "Cable Woodchop",
            "type": "compound",
            "primary_muscles": ["core"],
            "secondary_muscles": ["shoulders"],
            "equipment": ["cable"],
            "update": true,
            "force": true,
        }),
    ));
    assert_eq!(updated["updated"], true);
    assert_eq!(updated["exercise"]["type"], "compound");

    // Listed in syntax_exercises with metadata.
    let ex_list = structured(&client.call("syntax_exercises", json!({})));
    let woodchop = ex_list["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "Cable Woodchop")
        .expect("new custom exercise in list");
    assert_eq!(woodchop["custom"], true);
    assert_eq!(woodchop["id"], "cable-woodchop");
    assert_eq!(woodchop["primary_muscles"], json!(["core"]));

    // Routine set, list, show, remove via MCP.
    let r_set = structured(&client.call(
        "syntax_routine_set",
        json!({
            "title": "Core & Push",
            "exercises": ["bench press", "Cable Woodchop", "Ab Wheel"],
            "targets": [{ "muscle": "chest", "percent": 50 }, "core:50"],
        }),
    ));
    assert_eq!(r_set["slug"], "core-push");
    assert_eq!(
        r_set["exercises"],
        json!(["Bench Press", "Cable Woodchop", "Ab Wheel"])
    );
    assert_eq!(r_set["new_exercises"], json!(["Ab Wheel"]));

    let r_list = structured(&client.call("syntax_routine_list", json!({})));
    assert_eq!(r_list["count"], 2);

    let r_show = structured(&client.call("syntax_routine_show", json!({ "name": "core-push" })));
    assert_eq!(r_show["title"], "Core & Push");
    assert_eq!(r_show["targets"].as_array().unwrap().len(), 2);

    let r_rm = structured(&client.call("syntax_routine_remove", json!({ "name": "Core & Push" })));
    assert_eq!(r_rm["removed"], true);
    assert!(!vault.exists("programs/core-push.md"));

    // Remove custom exercise via MCP.
    let ex_rm = structured(&client.call(
        "syntax_exercises_remove",
        json!({ "name": "cable-woodchop" }),
    ));
    assert_eq!(ex_rm["removed"], true);

    let (rest, code) = client.finish();
    assert!(rest.is_empty(), "{rest:?}");
    assert_eq!(code, 0);
}

// ------------------------------------------------------------- goals and schedule

#[test]
fn goal_and_schedule_tools_round_trip_and_match_cli_json() {
    let vault = TempVault::sample();
    let mut client = Client::start(&vault.root);
    client.initialize();

    let empty = structured(&client.call("syntax_goal_list", json!({})));
    assert_eq!(empty["count"], 0);
    let empty = structured(&client.call("syntax_schedule_list", json!({})));
    assert_eq!(empty["count"], 0);
    assert_eq!(empty["next_planned"], Value::Null);

    let goal = structured(&client.call(
        "syntax_goal_set",
        json!({
            "title": "Bench 100kg",
            "target": "100kg x 5",
            "current": "85kg x 5",
            "target_date": "2027-03-01",
        }),
    ));
    assert_eq!(goal["id"], "bench-100kg");
    assert_eq!(goal["created"], true);
    assert_eq!(goal["status"], "active");

    let entry = structured(&client.call(
        "syntax_schedule_set",
        json!({
            "date": "2026-12-02",
            "title": "Push",
            "routine": "push",
            "goal": "bench-100kg",
            "exercises": ["bench press | 5x5", { "name": "Dips", "target": "3x10" }],
        }),
    ));
    assert_eq!(entry["warnings"], json!([]), "{entry}");
    assert_eq!(entry["exercises"][0]["name"], "Bench Press");
    assert_eq!(entry["exercises"][1]["target"], "3x10");

    // Partial update keeps the exercises and routine.
    let updated = structured(&client.call(
        "syntax_schedule_set",
        json!({ "date": "2026-12-02", "title": "Push", "status": "completed" }),
    ));
    assert_eq!(updated["created"], false);
    assert_eq!(updated["routine"], "push");
    assert_eq!(updated["exercises"].as_array().unwrap().len(), 2);

    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        ("syntax_goal_list", json!({}), vec!["goal", "list"]),
        (
            "syntax_goal_list",
            json!({ "status": "active" }),
            vec!["goal", "list", "--status", "active"],
        ),
        (
            "syntax_goal_show",
            json!({ "id": "bench-100kg" }),
            vec!["goal", "show", "bench-100kg"],
        ),
        ("syntax_schedule_list", json!({}), vec!["schedule", "list"]),
        (
            "syntax_schedule_list",
            json!({ "from": "2026-12-01", "to": "2026-12-31", "status": "completed" }),
            vec![
                "schedule",
                "list",
                "--from",
                "2026-12-01",
                "--to",
                "2026-12-31",
                "--status",
                "completed",
            ],
        ),
        (
            "syntax_schedule_show",
            json!({ "date": "2026-12-02" }),
            vec!["schedule", "show", "2026-12-02"],
        ),
    ];
    for (tool, arguments, cli) in cases {
        let from_mcp = structured(&client.call(tool, arguments.clone()));
        let mut args = cli.clone();
        args.push("--json");
        let from_cli = run(&vault.root, &args).json();
        assert_eq!(from_mcp, from_cli, "{tool} {arguments}");
    }
    let shown = structured(&client.call("syntax_goal_show", json!({ "id": "Bench 100KG" })));
    assert_eq!(shown["scheduled"][0]["date"], "2026-12-02");

    let goals = client.request("resources/read", json!({ "uri": "syntax://vault/goals" }));
    assert!(
        goals["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("# Goals\n\n## Bench 100kg\n")
    );
    let schedule = client.request(
        "resources/read",
        json!({ "uri": "syntax://vault/schedule" }),
    );
    assert!(
        schedule["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("routine: push\ngoal: bench-100kg\nstatus: completed\n")
    );

    let bad = tool_error(&client.call(
        "syntax_schedule_set",
        json!({ "date": "2026-13-01", "title": "x" }),
    ));
    assert!(bad.contains("YYYY-MM-DD"), "{bad}");
    let bad =
        tool_error(&client.call("syntax_goal_set", json!({ "title": "x", "status": "done" })));
    assert!(bad.contains("goal status"), "{bad}");
    let bad = tool_error(&client.call("syntax_goal_list", json!({ "bogus": 1 })));
    assert!(bad.contains("unknown argument"), "{bad}");

    let removed =
        structured(&client.call("syntax_schedule_remove", json!({ "date": "2026-12-02" })));
    assert_eq!(removed["removed"], true);
    let removed = structured(&client.call("syntax_goal_remove", json!({ "id": "bench-100kg" })));
    assert_eq!(removed["removed"], true);
    let again = structured(&client.call("syntax_goal_remove", json!({ "id": "bench-100kg" })));
    assert_eq!(again["removed"], false);
    assert_eq!(vault.read("goals.md"), "# Goals\n");
    assert_eq!(vault.read("schedule.md"), "# Schedule\n");
}

#[test]
fn timed_schedule_survives_edits_moves_and_rejected_writes() {
    let vault = TempVault::sample();
    vault.write(
        "schedule.md",
        "# Schedule\n\n## 2026-12-01 Legacy\nstatus: planned\nvenue: gym\n",
    );
    let mut client = Client::start(&vault.root);
    client.initialize();
    let set = "syntax_schedule_set";
    let mov = "syntax_schedule_move";
    let legacy = structured(&client.call(set, json!({"date":"2026-12-01","status":"completed"})));
    assert_eq!(legacy["id"], Value::Null);
    assert!(vault.read("schedule.md").contains("venue: gym"));
    let created = structured(&client.call(set,json!({"date":"2026-12-02","title":"Run","start":"07:05","duration":65,"routine":"push","note":"easy","exercises":["Dips"]})));
    let id = created["id"].as_str().unwrap();
    assert!(!id.is_empty());
    assert!(
        vault
            .read("schedule.md")
            .contains(&format!("id: {id}\nstart: 07:05\nduration: 65\n"))
    );
    let edited = structured(&client.call(
        set,
        json!({"date":"2026-12-02","title":"Intervals","start":"23:59"}),
    ));
    assert_eq!(edited["id"], id);
    let moved = structured(&client.call(mov, json!({"id":id,"date":"2026-12-04"})));
    assert_eq!(moved["date"], "2026-12-04");
    tool_error(&client.call("syntax_schedule_show", json!({"date":"2026-12-02"})));
    let done = structured(&client.call(
        set,
        json!({"id":id,"date":"2026-12-04","status":"completed"}),
    ));
    assert_eq!(done["status"], "completed");
    for field in [
        "id",
        "start",
        "duration",
        "routine",
        "exercises",
        "note",
        "title",
    ] {
        assert_eq!(done[field], edited[field]);
    }
    let before = vault.read("schedule.md");
    for (tool, args) in [
        (mov, json!({"id":id,"date":"2026-12-01"})),
        (mov, json!({"id":"missing","date":"2026-12-05"})),
        (mov, json!({"id":id,"date":"2026-02-30"})),
        (
            set,
            json!({"date":"2026-12-05","title":"Duplicate","id":id}),
        ),
        (set, json!({"date":"2026-12-04","id":"changed"})),
        (set, json!({"date":"2026-12-01","id":"../unsafe"})),
        (set, json!({"date":"2026-12-04","start":"24:00"})),
        (set, json!({"date":"2026-12-04","duration":0})),
        (set, json!({"date":"2026-12-04","duration":1.5})),
        (set, json!({"date":"2026-12-04","duration":1441})),
    ] {
        tool_error(&client.call(tool, args));
        assert_eq!(vault.read("schedule.md"), before);
    }
    let annotated = format!("intro line\r\n{before}");
    vault.write("schedule.md", &annotated);
    for (tool, args) in [
        (mov, json!({"id":id,"date":"2026-12-07"})),
        (set, json!({"date":"2026-12-04","title":"Easy run"})),
        ("syntax_schedule_remove", json!({"date":"2026-12-04"})),
    ] {
        let error = tool_error(&client.call(tool, args));
        assert!(error.contains("intro line"), "{error}");
        assert_eq!(vault.read("schedule.md").as_bytes(), annotated.as_bytes());
    }
    let duplicate = format!("{before}\n## 2026-12-08 Duplicate\nid: {id}\n");
    vault.write("schedule.md", &duplicate);
    tool_error(&client.call(mov, json!({"id":id,"date":"2026-12-07"})));
    assert_eq!(vault.read("schedule.md"), duplicate);
    assert_eq!(client.finish(), (vec![], 0));
}
