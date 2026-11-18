import type { WorkoutLog, ExerciseLog, SetLog } from "./types.js";
import type { ValidationResult } from "./validation.js";
import type { Stream, Streams, StreamMetric, Position, Lap, LapTrigger } from "./sdk-types.js";
import { validateWorkoutLog } from "./validation.js";
import { sanitizeText } from "./sanitize.js";

/**
 * Parse a .workout markdown file into a structured WorkoutLog.
 *
 * Expected format:
 *   # 2026-02-19 Push Day A
 *
 *   bodyweight: 78kg
 *   location: Home Gym
 *
 *   ## Bench Press
 *   - 80kg × 5
 *   - 80kg × 5 @RPE8 "felt strong"
 *
 *   > Session notes here.
 */
export function parseWorkout(content: string): WorkoutLog {
  // Extract fenced blocks first
  const fencedBlocks = extractFencedBlocks(content);

  // Strip fenced block lines from content before line-by-line parsing
  const strippedContent = stripFencedBlockLines(content);
  const lines = strippedContent.split("\n");

  const log: WorkoutLog = {
    date: "",
    title: "",
    metadata: {},
    exercises: [],
    notes: [],
  };

  let currentExercise: ExerciseLog | null = null;

  for (const line of lines) {
    const trimmed = line.trim();

    // Skip empty lines
    if (!trimmed) continue;

    // H1: # 2026-02-19 Push Day A
    if (trimmed.startsWith("# ") && !trimmed.startsWith("## ")) {
      const heading = trimmed.slice(2).trim();
      const dateMatch = heading.match(/^(\d{4}-\d{2}-\d{2})\s*(.*)/);
      if (dateMatch) {
        log.date = dateMatch[1];
        log.title = sanitizeText(dateMatch[2] || "");
      } else {
        log.title = sanitizeText(heading);
      }
      continue;
    }

    // H2/H3: ## Exercise Name or ### Exercise Name
    if (trimmed.startsWith("## ") || trimmed.startsWith("### ")) {
      const sliceLen = trimmed.startsWith("### ") ? 4 : 3;
      // Strip leading numbering like "1. ", "1) ", "1 - "
      const exerciseName = trimmed
        .slice(sliceLen)
        .trim()
        .replace(/^\d+[.)-]\s*/, "");
      currentExercise = {
        name: sanitizeText(exerciseName),
        sets: [],
      };
      log.exercises.push(currentExercise);
      continue;
    }

    // Blockquote: > notes
    if (trimmed.startsWith("> ")) {
      log.notes.push(sanitizeText(trimmed.slice(2).trim()));
      continue;
    }

    // Set line: - 80kg × 5 @RPE8 *warmup* "note"
    if (trimmed.startsWith("- ") && currentExercise) {
      const set = parseSetLine(trimmed.slice(2).trim());
      currentExercise.sets.push(set);
      continue;
    }

    // Metadata: key: value (before any exercise)
    if (!currentExercise && trimmed.includes(":")) {
      const colonIdx = trimmed.indexOf(":");
      const key = trimmed.slice(0, colonIdx).trim();
      const value = trimmed.slice(colonIdx + 1).trim();
      if (key && value) {
        const metaKey = camelCase(key);
        log.metadata[metaKey] = sanitizeText(value);
      }
      continue;
    }
  }

  // Wire streams from fenced blocks
  const streams = parseStreamsBlocks(fencedBlocks);
  if (streams) {
    log.streams = streams;
  }

  // Wire laps from fenced blocks
  const lapsRaw = fencedBlocks.get("laps");
  if (lapsRaw) {
    const laps = parseLapsBlock(lapsRaw);
    if (laps.length > 0) {
      log.laps = laps;
    }
  }

  return log;
}

/** Strip fenced block lines (opening fence, content, closing fence) from content */
function stripFencedBlockLines(content: string): string {
  const lines = content.split("\n");
  const result: string[] = [];
  let inBlock = false;

  for (const line of lines) {
    const trimmed = line.trim();
    if (inBlock) {
      if (trimmed === "```") {
        inBlock = false;
      }
      // Skip all lines inside fenced blocks (and the fences themselves)
      continue;
    }
    if (trimmed.match(/^```\S+$/)) {
      inBlock = true;
      continue;
    }
    result.push(line);
  }

  return result.join("\n");
}

/**
 * Parse a single set line like:
 *   80kg × 5 @RPE8 *warmup* "felt strong"
 *   BW × 12
 *   25lbs × 10
 *   30s (timed)
 */
function parseSetLine(line: string): SetLog {
  const set: SetLog = {};

  // Check for warmup
  if (line.includes("*warmup*")) {
    set.warmup = true;
    line = line.replace("*warmup*", "").trim();
  }

  // Extract note in quotes
  const noteMatch = line.match(/"([^"]+)"/);
  if (noteMatch) {
    set.note = sanitizeText(noteMatch[1]);
    line = line.replace(noteMatch[0], "").trim();
  }

  // Extract RPE
  const rpeMatch = line.match(/@RPE\s*(\d+(?:\.\d+)?)/i);
  if (rpeMatch) {
    set.rpe = parseFloat(rpeMatch[1]);
    line = line.replace(rpeMatch[0], "").trim();
  }

  // Check for "Distance: 5km" or "Pace: 5:30/km" style lines
  const labelMatch = line.match(/^(Distance|Pace|Target|Time|Duration)\s*:\s*(.+)/i);
  if (labelMatch) {
    const label = labelMatch[1].toLowerCase();
    const val = labelMatch[2].trim();
    if (label === "distance") {
      set.distance = val;
    } else if (label === "pace") {
      set.note = `Pace: ${val}`;
    } else if (label === "time" || label === "duration") {
      set.duration = val;
    } else if (label === "target") {
      set.note = `Target: ${val}`;
    }
    return set;
  }

  // Check for cardio: distance × time (e.g. "5km × 25:00" or "5km x 25:00")
  const cardioMatch = line.match(
    /^(\d+(?:\.\d+)?)\s*(km|mi|miles?|m|meters?)\s*[×x]\s*(\d+(?::\d{2})?(?::\d{2})?)/i,
  );
  if (cardioMatch) {
    set.distance = `${cardioMatch[1]}${cardioMatch[2].toLowerCase()}`;
    set.duration = cardioMatch[3];
    return set;
  }

  // Check for bare distance (e.g. "5km", "2.5mi")
  const bareDistanceMatch = line.match(/^(\d+(?:\.\d+)?)\s*(km|mi|miles?|m|meters?)$/i);
  if (bareDistanceMatch) {
    set.distance = `${bareDistanceMatch[1]}${bareDistanceMatch[2].toLowerCase()}`;
    return set;
  }

  // Check for timed set (e.g. "30s" or "1:30")
  const timedMatch = line.match(/^(\d+(?::\d{2})?[sm]?)$/);
  if (timedMatch) {
    set.duration = timedMatch[1];
    return set;
  }

  // Parse weight × reps
  // Supports: 80kg × 5, 80 × 5, BW × 12, 25lbs × 10
  const weightRepsMatch = line.match(/^(BW|\d+(?:\.\d+)?)\s*(kg|lbs)?\s*[×x]\s*(\d+)/i);
  if (weightRepsMatch) {
    const weightStr = weightRepsMatch[1];
    if (weightStr.toUpperCase() === "BW") {
      set.unit = "bw";
    } else {
      set.weight = parseFloat(weightStr);
      set.unit = (weightRepsMatch[2]?.toLowerCase() as "kg" | "lbs") || "kg";
    }
    set.reps = parseInt(weightRepsMatch[3], 10);
  }

  return set;
}

/**
 * Parse and validate a .workout file. Returns the parsed log
 * alongside a ValidationResult with any errors found.
 */
export function parseAndValidate(content: string): {
  log: WorkoutLog;
  validation: ValidationResult;
} {
  const log = parseWorkout(content);
  const validation = validateWorkoutLog(log);
  return { log, validation };
}

/**
 * Extract fenced code blocks from markdown content.
 * Looks for blocks like:
 *   ```streams:heartrate
 *   timestamp,value;...
 *   ```
 * Returns a Map of block type (e.g. "streams:heartrate", "laps") to trimmed content.
 */
export function extractFencedBlocks(content: string): Map<string, string> {
  const blocks = new Map<string, string>();
  const lines = content.split("\n");
  let currentBlock: string | null = null;
  let currentLines: string[] = [];

  for (const line of lines) {
    const trimmed = line.trim();

    if (currentBlock !== null) {
      if (trimmed === "```") {
        blocks.set(currentBlock, currentLines.join("\n").trim());
        currentBlock = null;
        currentLines = [];
      } else {
        currentLines.push(line);
      }
    } else {
      const openMatch = trimmed.match(/^```(\S+)$/);
      if (openMatch) {
        currentBlock = openMatch[1];
        currentLines = [];
      }
    }
  }

  return blocks;
}

const METRIC_MAP: Record<string, StreamMetric> = {
  heartrate: "HeartRate",
  speed: "Speed",
  cadence: "Cadence",
  power: "Power",
  altitude: "Altitude",
  grade: "Grade",
  temperature: "Temperature",
  position: "Position",
};

/** Result of parsing a single stream block — includes timestamps alongside the Stream. */
interface ParsedStream {
  stream: Stream;
  timestamps: number[];
}

/**
 * Normalize raw block content into semicolon-separated samples.
 * Multi-line content is joined with semicolons.
 */
function normalizeSamples(raw: string): string[] {
  return raw
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .join(";")
    .split(";")
    .map((s) => s.trim())
    .filter(Boolean);
}

/**
 * Parse a single stream block's raw content into a Stream with timestamps.
 * Format: "timestamp,value;timestamp,value;..." (semicolon-separated samples)
 * For position streams: "timestamp,lat,lng[,altitude];..."
 * Malformed samples are skipped.
 */
export function parseStreamBlock(metricName: string, raw: string): Stream {
  const { stream } = parseStreamBlockWithTimestamps(metricName, raw);
  return stream;
}

function parseStreamBlockWithTimestamps(metricName: string, raw: string): ParsedStream {
  const metric: StreamMetric = METRIC_MAP[metricName.toLowerCase()] ?? { Custom: metricName };
  const isPosition = metric === "Position";
  const samples = normalizeSamples(raw);
  const timestamps: number[] = [];

  if (isPosition) {
    const values: Array<Position | null> = [];
    for (const sample of samples) {
      const parts = sample.split(",").map((p) => p.trim());
      if (parts.length < 3) continue;
      const ts = parseFloat(parts[0]);
      const lat = parseFloat(parts[1]);
      const lng = parseFloat(parts[2]);
      if (isNaN(ts) || isNaN(lat) || isNaN(lng)) continue;
      timestamps.push(ts);
      const pos: Position = { lat, lng };
      if (parts.length >= 4) {
        const alt = parseFloat(parts[3]);
        if (!isNaN(alt)) pos.altitude = alt;
      }
      values.push(pos);
    }
    return { stream: { metric, data: { type: "Position", values } }, timestamps };
  } else {
    const values: number[] = [];
    for (const sample of samples) {
      const parts = sample.split(",").map((p) => p.trim());
      if (parts.length < 2) continue;
      const ts = parseFloat(parts[0]);
      const val = parseFloat(parts[1]);
      if (isNaN(ts) || isNaN(val)) continue;
      timestamps.push(ts);
      values.push(val);
    }
    return { stream: { metric, data: { type: "Scalar", values } }, timestamps };
  }
}

/**
 * Collect all "streams:*" blocks from the fenced block map and build a Streams object.
 * Returns null if no stream blocks are found.
 * Uses the first channel's timestamps as the shared timestamp axis.
 */
export function parseStreamsBlocks(blocks: Map<string, string>): Streams | null {
  const channels: Stream[] = [];
  let sharedTimestamps: number[] = [];

  for (const [key, raw] of blocks) {
    if (!key.startsWith("streams:")) continue;
    const metricName = key.slice("streams:".length);
    const { stream, timestamps } = parseStreamBlockWithTimestamps(metricName, raw);

    // Use first channel's timestamps as the shared axis
    if (sharedTimestamps.length === 0) {
      sharedTimestamps = timestamps;
    }

    channels.push(stream);
  }

  if (channels.length === 0) return null;

  return { timestamps: sharedTimestamps, channels };
}

const TRIGGER_MAP: Record<string, LapTrigger> = {
  manual: "Manual",
  distance: "Distance",
  time: "Time",
  auto: "Auto",
  heartratezone: "HeartRateZone",
};

/**
 * Parse a markdown table of laps into Lap[].
 * Expected format:
 *   | # | Name | Distance | Duration | Avg HR | Pace | Trigger |
 *   |---|------|----------|----------|--------|------|---------|
 *   | 1 | km 1 | 1000m   | 5:30     | 135    |      | distance |
 */
export function parseLapsBlock(raw: string): Lap[] {
  const lines = raw
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);

  if (lines.length < 3) return []; // need header, separator, at least one data row

  // Parse header to find column indices
  const headerCells = lines[0]
    .split("|")
    .map((c) => c.trim().toLowerCase())
    .filter(Boolean);

  const colIdx: Record<string, number> = {};
  for (let i = 0; i < headerCells.length; i++) {
    const h = headerCells[i];
    if (h === "#") colIdx["#"] = i;
    else if (h === "name") colIdx["name"] = i;
    else if (h === "distance") colIdx["distance"] = i;
    else if (h === "duration") colIdx["duration"] = i;
    else if (h === "avg hr") colIdx["avg_hr"] = i;
    else if (h === "pace") colIdx["pace"] = i;
    else if (h === "trigger") colIdx["trigger"] = i;
  }

  // Skip separator row (line 1), process data rows (line 2+)
  const laps: Lap[] = [];
  for (let i = 2; i < lines.length; i++) {
    const cells = lines[i]
      .split("|")
      .map((c) => c.trim())
      .filter(Boolean);

    if (cells.length === 0) continue;

    // Parse trigger
    const triggerStr =
      (colIdx["trigger"] !== undefined ? cells[colIdx["trigger"]] : "manual") || "manual";
    const trigger: LapTrigger = TRIGGER_MAP[triggerStr.toLowerCase()] ?? { Custom: triggerStr };

    // Parse name
    const name = colIdx["name"] !== undefined ? cells[colIdx["name"]] || null : null;

    // Build summary
    const summary: Record<string, number> = {};

    if (colIdx["distance"] !== undefined) {
      const dist = parseDistance(cells[colIdx["distance"]]);
      if (dist !== null) summary.distance = dist;
    }

    if (colIdx["duration"] !== undefined) {
      const dur = parseDuration(cells[colIdx["duration"]]);
      if (dur !== null) summary.duration = dur;
    }

    if (colIdx["avg_hr"] !== undefined) {
      const hr = parseFloat(cells[colIdx["avg_hr"]]);
      if (!isNaN(hr)) summary.avg_hr = hr;
    }

    const lap: Lap = { trigger };
    if (name) lap.name = name;
    if (Object.keys(summary).length > 0) lap.summary = summary;

    laps.push(lap);
  }

  return laps;
}

/** Parse distance string: "1000m" → 1000, "1km" → 1000, "1mi" → 1609.344 */
function parseDistance(str: string): number | null {
  if (!str) return null;
  const match = str.trim().match(/^(\d+(?:\.\d+)?)\s*(m|km|mi)$/i);
  if (!match) return null;
  const val = parseFloat(match[1]);
  const unit = match[2].toLowerCase();
  if (unit === "km") return val * 1000;
  if (unit === "mi") return val * 1609.344;
  return val; // meters
}

/** Parse duration string: "5:30" → 330 seconds, "1:05:30" → 3930 seconds */
function parseDuration(str: string): number | null {
  if (!str) return null;
  const parts = str.trim().split(":").map(Number);
  if (parts.some(isNaN)) return null;
  if (parts.length === 2) return parts[0] * 60 + parts[1];
  if (parts.length === 3) return parts[0] * 3600 + parts[1] * 60 + parts[2];
  return null;
}

function camelCase(str: string): string {
  return str.toLowerCase().replace(/[-_\s]+(.)?/g, (_, c) => (c ? c.toUpperCase() : ""));
}
