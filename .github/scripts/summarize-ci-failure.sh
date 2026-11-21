#!/usr/bin/env bash
# Print the failed step name and a short error summary. Write the full
# fetched job log (and any safe local logs) under $RUNNER_TEMP/ci-failure-logs.
# Never prints tokens, keys, or PEM material.
set -euo pipefail

OUT="${RUNNER_TEMP:-/tmp}/ci-failure-logs"
mkdir -p "$OUT"
SUMMARY="$OUT/summary.txt"
FULL_LOG="$OUT/job-${GITHUB_JOB:-unknown}.log"

redact() {
  # Filter stdin to stdout, dropping or masking secret-like lines.
  python3 -c '
import re, sys
pat = re.compile(r"(?i)(api[_-]?key|asc_key|asc_issuer|authkey|private[_-]?key|-----BEGIN|bearer\s+[A-Za-z0-9._\-]+|ghp_[A-Za-z0-9]+|github_pat_[A-Za-z0-9_]+|password\s*[:=])")
for line in sys.stdin:
    if pat.search(line):
        sys.stdout.write("[redacted secret-like line]\n")
    else:
        sys.stdout.write(line)
'
}

: >"$SUMMARY"
{
  echo "Failed job: ${GITHUB_JOB:-unknown}"
  echo "Workflow: ${GITHUB_WORKFLOW:-unknown}"
  echo "Run: ${GITHUB_RUN_ID:-unknown} attempt ${GITHUB_RUN_ATTEMPT:-unknown}"
  echo "Repository: ${GITHUB_REPOSITORY:-unknown}"
  echo "SHA: ${GITHUB_SHA:-unknown}"
} >>"$SUMMARY"

JOB_JSON="$OUT/jobs.json"
FAILED_STEP=""
if command -v gh >/dev/null 2>&1 && [[ -n "${GITHUB_TOKEN:-${GH_TOKEN:-}}" && -n "${GITHUB_REPOSITORY:-}" && -n "${GITHUB_RUN_ID:-}" ]]; then
  if gh api "repos/${GITHUB_REPOSITORY}/actions/runs/${GITHUB_RUN_ID}/jobs" >"$JOB_JSON" 2>"$OUT/gh-api.err"; then
    python3 - "$JOB_JSON" "${GITHUB_JOB:-}" "$OUT" <<'PY' || true
import json, os, sys
jobs_path, job_id, out_dir = sys.argv[1], sys.argv[2], sys.argv[3]
data = json.load(open(jobs_path))
jobs = data.get("jobs") or []
# Prefer the in-progress / failed job whose name or job id matches GITHUB_JOB.
candidates = []
for job in jobs:
    name = job.get("name") or ""
    # GITHUB_JOB is the job id. The API returns the name field (may include matrix).
    key = (job.get("name") or "") + " " + str(job.get("id") or "")
    candidates.append(job)
# Match this runner first: same runner_name or in_progress/failure
chosen = None
for job in jobs:
    conclusion = job.get("conclusion")
    status = job.get("status")
    if status in {"in_progress", "queued"} or conclusion in {"failure", "cancelled", "timed_out"}:
        # later we still try all failed steps in this run for this job name-ish
        chosen = job
        # keep going; prefer exact runner if available
        break
# Better: pick jobs for this workflow run that failed or are still running
running_or_failed = [j for j in jobs if (j.get("status") == "in_progress") or (j.get("conclusion") in {"failure", "cancelled", "timed_out"})]
# If several, pick the one whose name starts with no-op; write all failed step names
steps_out = os.path.join(out_dir, "failed-steps.txt")
lines = []
job_ids = []
for job in running_or_failed or jobs:
    for step in job.get("steps") or []:
        conclusion = step.get("conclusion")
        if conclusion in {"failure", "cancelled", "timed_out"}:
            lines.append(f"{job.get('name')}: {step.get('name')} ({conclusion})")
            if job.get("id") not in job_ids:
                job_ids.append(job.get("id"))
open(steps_out, "w").write("\n".join(lines) + ("\n" if lines else ""))
open(os.path.join(out_dir, "job-ids.txt"), "w").write("\n".join(str(i) for i in job_ids if i) + "\n")
if lines:
    print(lines[-1])
PY
    if [[ -s "$OUT/failed-steps.txt" ]]; then
      echo "Failed step(s):" >>"$SUMMARY"
      cat "$OUT/failed-steps.txt" >>"$SUMMARY"
      FAILED_STEP=$(tail -n 1 "$OUT/failed-steps.txt")
    fi
    # Fetch official logs for those jobs (zip via API) if possible; fall back to gh run view.
    if [[ -s "$OUT/job-ids.txt" ]]; then
      while IFS= read -r jid; do
        [[ -n "$jid" ]] || continue
        if gh api "repos/${GITHUB_REPOSITORY}/actions/jobs/${jid}/logs" >"$OUT/job-${jid}.log" 2>>"$OUT/gh-api.err"; then
          :
        fi
      done < "$OUT/job-ids.txt"
    fi
    if ! ls "$OUT"/job-*.log >/dev/null 2>&1; then
      gh run view "$GITHUB_RUN_ID" --repo "$GITHUB_REPOSITORY" --log-failed >"$FULL_LOG" 2>>"$OUT/gh-api.err" || true
    else
      cat "$OUT"/job-*.log >"$FULL_LOG" 2>/dev/null || true
    fi
  else
    echo "Could not query the Actions API for the failed step (permissions or gh)." >>"$SUMMARY"
  fi
else
  echo "gh or GITHUB_TOKEN is not available; listing this job only." >>"$SUMMARY"
fi

# Safe local logs only. Do not recurse all of RUNNER_TEMP (signing jobs keep
# short-lived key material there).
collect_local() {
  local dest="$OUT/local"
  mkdir -p "$dest"
  local dd="${RUNNER_TEMP:-}/dd/Logs"
  if [[ -d "$dd" ]]; then
    find "$dd" -type f \( -name '*.txt' -o -name '*.log' \) -size -5M -print0 2>/dev/null \
      | python3 -c '
import os, sys, shutil
dest = sys.argv[1]
skip = ("key", "p8", "p12", "authkey", "private", "cert", "jwt", "pem", "asc_")
for raw in sys.stdin.buffer.read().split(b"\0"):
    if not raw: continue
    path = raw.decode("utf-8", "replace")
    low = path.lower()
    if any(s in low for s in skip):
        continue
    name = os.path.basename(path)
    shutil.copy2(path, os.path.join(dest, name))
' "$dest" || true
  fi
}
collect_local

# Build a redacted view of whatever full log we have, for printing.
PRINT_SRC=""
if [[ -s "$FULL_LOG" ]]; then
  PRINT_SRC="$FULL_LOG"
elif ls "$OUT"/job-*.log >/dev/null 2>&1; then
  PRINT_SRC=$(ls "$OUT"/job-*.log | head -n 1)
fi

echo "========================================"
if [[ -n "$FAILED_STEP" ]]; then
  echo "Failed step: $FAILED_STEP"
else
  echo "Failed job: ${GITHUB_JOB:-unknown} (failed step name unavailable in this environment)"
fi
echo "----------------------------------------"
echo "Error summary (error|fail|panic, max 40):"
if [[ -n "$PRINT_SRC" && -s "$PRINT_SRC" ]]; then
  redact < "$PRINT_SRC" | grep -Ei 'error|fail|panic' | head -n 40 || echo "(none)"
  echo "----------------------------------------"
  echo "Last 40 log lines:"
  redact < "$PRINT_SRC" | tail -n 40
else
  echo "(no fetched log; see the Actions log or the uploaded artifact if local files were found)"
  cat "$SUMMARY"
fi
echo "========================================"
echo "Logs written under $OUT"
# Also copy the printed summary into the artifact
cp "$SUMMARY" "$OUT/summary.txt"
