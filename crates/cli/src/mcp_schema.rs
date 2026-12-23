use serde_json::{Value, json};

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn exercise_items() -> Value {
    json!({
        "anyOf": [
            { "type": "string", "description": "`Name` or `Name | Target`" },
            {
                "type": "object",
                "properties": { "name": { "type": "string" }, "target": { "type": "string" } },
                "required": ["name"],
                "additionalProperties": false
            }
        ]
    })
}

fn date_schema() -> Value {
    json!({ "type": "string", "description": "YYYY-MM-DD" })
}

pub(crate) fn tool_definitions() -> Vec<Value> {
    let mut tools = Vec::new();
    tools.extend(query_tools());
    tools.extend(exercise_tools());
    tools.extend(routine_tools());
    tools.extend(planning_tools());
    tools.extend(goal_tools());
    tools.extend(schedule_tools());
    tools
}

fn query_tools() -> Vec<Value> {
    let exercise_name =
        json!({ "type": "string", "description": "Exercise name, matched case-insensitively." });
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
    ]
}

fn exercise_tools() -> Vec<Value> {
    vec![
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
    ]
}

fn routine_tools() -> Vec<Value> {
    vec![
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
                "exercises": { "type": "array", "minItems": 1, "items": exercise_items() },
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
    ]
}

fn planning_tools() -> Vec<Value> {
    vec![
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
                "scheduled": date_schema(),
                "exercises": { "type": "array", "minItems": 1, "items": exercise_items() }
            }), &["title", "exercises"]),
        }),
        json!({
            "name": "syntax_next_clear",
            "description": "Delete next.md. `cleared` is false when there was nothing to delete.",
            "inputSchema": schema(json!({}), &[]),
        }),
    ]
}

fn goal_tools() -> Vec<Value> {
    let goal_status =
        json!({ "type": "string", "enum": ["active", "completed", "paused", "archived"] });
    vec![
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
                "target_date": date_schema(),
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
    ]
}

fn schedule_tools() -> Vec<Value> {
    let schedule_id = json!({"type":"string","pattern":"^[A-Za-z0-9_-]{1,64}$","description":"Stable, case-sensitive session ID."});
    let schedule_status = json!({ "type": "string", "enum": ["planned", "completed", "skipped"] });
    let date = date_schema();
    vec![
        json!({
            "name": "syntax_schedule_list",
            "description": "List schedule.md entries sorted by date, optionally within from..to (inclusive) and by status. Also returns `next_planned`, the first planned entry on or after today.",
            "inputSchema": schema(json!({ "from": date, "to": date, "status": schedule_status }), &[]),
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
                "exercises": { "type": "array", "items": exercise_items() }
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
