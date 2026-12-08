---
name: syntax
description: Review strength training and plan workouts in a Syntax Markdown vault using the Syntax CLI or its MCP server.
---

# Syntax training vault

Use the Syntax tools for history, personal records, working volume, and
validation. Prefer MCP when the client is connected. Use the CLI from a known
vault with `syntax --vault PATH <command> --json`.

| Task | MCP tool | CLI command |
| --- | --- | --- |
| Review workouts and volume | `syntax_summary` | `summary` |
| Review sets for one exercise | `syntax_history` | `history --exercise "Bench Press"` |
| Get personal records | `syntax_pr` | `pr` |
| Inspect exercise names | `syntax_exercises` | `exercises` |
| Read coaching context | `syntax_coach_show` | `coach show` |
| Inspect the current plan | `syntax_next_show` | `next show` |
| Write the next session | `syntax_next_set` | `next set --title TITLE --exercise "Name | Target"` |
| Verify the vault | `syntax_validate` | `validate` |

For a review, get the summary, PRs, and history for the lifts in question.
Use the reported values for working sets, volume, and estimated 1RM.

Before changing a plan, read the coach profile, current plan, and relevant
exercise history. Use the exercise spellings from the catalog. Write the plan
through Syntax and check the result with `next show` or `validate`.

Use the Syntax commands for routines and custom exercises. Get the user's
confirmation before editing or deleting workout history. If neither tool is
available, use [the vault format reference](FORMAT.md) for read-only review and
report that tool-based stats and writes are unavailable.
