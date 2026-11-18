import type { WorkoutLog } from "./types.js";

export interface ValidationError {
  field: string;
  message: string;
}

export interface ValidationResult {
  valid: boolean;
  errors: ValidationError[];
}

const MAX_WEIGHT = 1500;
const MAX_REPS = 999;
const MAX_NAME_LENGTH = 200;

function isValidDate(dateStr: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(dateStr)) return false;
  const [y, m, d] = dateStr.split("-").map(Number);
  const date = new Date(y, m - 1, d);
  return date.getFullYear() === y && date.getMonth() === m - 1 && date.getDate() === d;
}

export function validateWorkoutLog(log: WorkoutLog): ValidationResult {
  const errors: ValidationError[] = [];

  // Date
  if (!log.date) {
    errors.push({ field: "date", message: "Date is required" });
  } else if (!isValidDate(log.date)) {
    errors.push({ field: "date", message: `Invalid date: ${log.date}` });
  }

  // Title
  if (log.title.length > MAX_NAME_LENGTH) {
    errors.push({ field: "title", message: `Title exceeds ${MAX_NAME_LENGTH} characters` });
  }

  // Exercises
  for (let i = 0; i < log.exercises.length; i++) {
    const ex = log.exercises[i];
    const prefix = `exercises[${i}]`;

    if (!ex.name.trim()) {
      errors.push({ field: `${prefix}.name`, message: "Exercise name is empty" });
    } else if (ex.name.length > MAX_NAME_LENGTH) {
      errors.push({
        field: `${prefix}.name`,
        message: `Exercise name exceeds ${MAX_NAME_LENGTH} characters`,
      });
    }

    for (let j = 0; j < ex.sets.length; j++) {
      const set = ex.sets[j];
      const setPrefix = `${prefix}.sets[${j}]`;

      if (set.weight !== undefined && (set.weight < 0 || set.weight > MAX_WEIGHT)) {
        errors.push({
          field: `${setPrefix}.weight`,
          message: `Weight ${set.weight} out of range 0–${MAX_WEIGHT}`,
        });
      }
      if (set.reps !== undefined && (set.reps < 0 || set.reps > MAX_REPS)) {
        errors.push({
          field: `${setPrefix}.reps`,
          message: `Reps ${set.reps} out of range 0–${MAX_REPS}`,
        });
      }
      if (set.rpe !== undefined && (set.rpe < 1 || set.rpe > 10)) {
        errors.push({ field: `${setPrefix}.rpe`, message: `RPE ${set.rpe} out of range 1–10` });
      }
    }
  }

  return { valid: errors.length === 0, errors };
}
