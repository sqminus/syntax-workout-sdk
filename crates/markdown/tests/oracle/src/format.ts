import type { WorkoutLog, SetLog } from "./types.js";
import type { Stream, Lap, StreamMetric } from "./sdk-types.js";

const META_KEY_DISPLAY: Record<string, string> = {
  bodyweight: "bodyweight",
  location: "location",
  duration: "duration",
  type: "type",
  distance: "distance",
  pace: "pace",
  heartRate: "heart_rate",
  source: "source",
  route: "route",
  healthkitUuid: "healthkit_uuid",
  healthkitSource: "healthkit_source",
  calories: "calories",
  avgHeartRate: "avg_heart_rate",
  maxHeartRate: "max_heart_rate",
  syncedToHealthkit: "synced_to_healthkit",
  syncedAt: "synced_at",
  hrSamples: "hr_samples",
  avgCadence: "avg_cadence",
  elevationGain: "elevation_gain",
  elevationLoss: "elevation_loss",
  avgSpeed: "avg_speed",
  maxSpeed: "max_speed",
  indoor: "indoor",
  weather: "weather",
  swimmingLocation: "swimming_location",
  lapLength: "lap_length",
  strokeCount: "stroke_count",
  flightsClimbed: "flights_climbed",
  timezone: "timezone",
  laps: "laps",
  events: "events",
  runningPower: "running_power",
  runningCadence: "running_cadence",
  groundContactTime: "ground_contact_time",
  verticalOscillation: "vertical_oscillation",
  strideLength: "stride_length",
  cyclingPower: "cycling_power",
  cyclingCadence: "cycling_cadence",
  vo2max: "vo2max",
  hrv: "hrv",
};

/**
 * Format a WorkoutLog back into .workout markdown text.
 * Round-trips cleanly with parseWorkout().
 */
export function formatWorkout(log: WorkoutLog): string {
  const lines: string[] = [];

  // Header
  const heading = log.date ? `# ${log.date}${log.title ? " " + log.title : ""}` : `# ${log.title}`;
  lines.push(heading);
  lines.push("");

  // Metadata — default source to "syntax" if not set
  if (!log.metadata.source) {
    log.metadata.source = "syntax";
  }
  const metaEntries = Object.entries(log.metadata).filter(([, v]) => v !== undefined);
  if (metaEntries.length > 0) {
    for (const [key, value] of metaEntries) {
      const displayKey = META_KEY_DISPLAY[key] || key;
      lines.push(`${displayKey}: ${value}`);
    }
    lines.push("");
  }

  // Exercises
  for (const exercise of log.exercises) {
    lines.push(`## ${exercise.name}`);
    for (const set of exercise.sets) {
      lines.push(`- ${formatSet(set)}`);
    }
    lines.push("");
  }

  // Laps
  if (log.laps && log.laps.length > 0) {
    lines.push(formatLapsBlock(log.laps));
    lines.push("");
  }

  // Streams
  if (log.streams && log.streams.channels && log.streams.channels.length > 0) {
    for (const channel of log.streams.channels) {
      lines.push(formatStreamBlock(channel, log.streams.timestamps));
      lines.push("");
    }
  }

  // Notes
  if (log.notes.length > 0) {
    for (const note of log.notes) {
      lines.push(`> ${note}`);
    }
    lines.push("");
  }

  // Watermark
  lines.push("---");
  lines.push("*syntax*");
  lines.push("");

  return lines.join("\n").trimEnd() + "\n";
}

/** Convert a StreamMetric to the block name used in fenced code blocks. */
export function metricToBlockName(metric: StreamMetric): string {
  if (typeof metric === "string") {
    return metric.toLowerCase().replace("heartrate", "heartrate");
  }
  // Custom metric
  return metric.Custom.toLowerCase();
}

/** Format a single Stream as a fenced code block. */
export function formatStreamBlock(stream: Stream, timestamps: number[]): string {
  const blockName = metricToBlockName(stream.metric);
  const isPosition = stream.data.type === "Position";

  const samples: string[] = [];
  const values = stream.data.values;

  for (let i = 0; i < values.length; i++) {
    const ts = timestamps[i] ?? i;
    if (isPosition && stream.data.type === "Position") {
      const pos = stream.data.values[i];
      if (pos == null) continue;
      let sample = `${ts},${pos.lat},${pos.lng}`;
      if (pos.altitude != null) {
        sample += `,${pos.altitude}`;
      }
      samples.push(sample);
    } else if (stream.data.type === "Scalar") {
      samples.push(`${ts},${stream.data.values[i]}`);
    }
  }

  return `\`\`\`streams:${blockName}\n${samples.join(";")}\n\`\`\``;
}

/** Format Lap[] as a fenced markdown table block. */
export function formatLapsBlock(laps: Lap[]): string {
  // Determine which columns have data
  const hasName = laps.some((l) => l.name);
  const hasDistance = laps.some((l) => l.summary?.distance != null);
  const hasDuration = laps.some((l) => l.summary?.duration != null);
  const hasAvgHr = laps.some((l) => l.summary?.avg_hr != null);
  const hasTrigger = laps.some((l) => l.trigger != null);

  // Build header
  const headers: string[] = ["#"];
  if (hasName) headers.push("Name");
  if (hasDistance) headers.push("Distance");
  if (hasDuration) headers.push("Duration");
  if (hasAvgHr) headers.push("Avg HR");
  if (hasTrigger) headers.push("Trigger");

  const separator = headers.map(() => "---").join(" | ");
  const headerLine = `| ${headers.join(" | ")} |`;
  const separatorLine = `| ${separator} |`;

  const rows: string[] = [];
  for (let i = 0; i < laps.length; i++) {
    const lap = laps[i];
    const cells: string[] = [String(i + 1)];

    if (hasName) cells.push(lap.name ?? "");
    if (hasDistance) {
      const d = lap.summary?.distance;
      cells.push(d != null ? `${d}m` : "");
    }
    if (hasDuration) {
      const s = lap.summary?.duration;
      if (s != null) {
        const mins = Math.floor(s / 60);
        const secs = Math.round(s % 60);
        cells.push(`${mins}:${secs.toString().padStart(2, "0")}`);
      } else {
        cells.push("");
      }
    }
    if (hasAvgHr) {
      const hr = lap.summary?.avg_hr;
      cells.push(hr != null ? String(hr) : "");
    }
    if (hasTrigger) {
      const t = lap.trigger;
      if (typeof t === "string") {
        cells.push(t.toLowerCase());
      } else {
        cells.push(t.Custom.toLowerCase());
      }
    }

    rows.push(`| ${cells.join(" | ")} |`);
  }

  return `\`\`\`laps\n${headerLine}\n${separatorLine}\n${rows.join("\n")}\n\`\`\``;
}

function formatSet(set: SetLog): string {
  const parts: string[] = [];

  // Timed set
  if (set.duration && !set.weight && !set.reps) {
    parts.push(set.duration);
  } else {
    // Weight × Reps
    if (set.unit === "bw") {
      parts.push("BW");
    } else if (set.weight !== undefined) {
      parts.push(`${set.weight}${set.unit || "kg"}`);
    }

    if (set.reps !== undefined) {
      if (parts.length > 0) {
        parts.push("×");
        parts.push(String(set.reps));
      } else {
        parts.push(`${set.reps} reps`);
      }
    }
  }

  // Annotations
  if (set.rpe !== undefined) {
    parts.push(`@RPE${set.rpe}`);
  }

  if (set.warmup) {
    parts.push("*warmup*");
  }

  if (set.note) {
    parts.push(`"${set.note}"`);
  }

  return parts.join(" ");
}
