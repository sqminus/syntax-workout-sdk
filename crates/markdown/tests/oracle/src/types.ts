// ── Workout Log Types ──

import type { Streams, Lap } from "./sdk-types.js";

export interface WorkoutLog {
  date: string; // YYYY-MM-DD
  title: string; // e.g. "Push Day A"
  metadata: WorkoutMetadata;
  exercises: ExerciseLog[];
  notes: string[]; // blockquote lines
  streams?: Streams; // time-series data from fenced blocks
  laps?: Lap[]; // split/lap data from fenced blocks
}

export interface WorkoutMetadata {
  bodyweight?: string; // e.g. "78kg"
  location?: string; // e.g. "Home Gym"
  duration?: string; // e.g. "52min"
  type?: string; // e.g. "run" for cardio
  distance?: string; // e.g. "5.2km"
  pace?: string; // e.g. "5:29/km"
  heartRate?: string; // e.g. "152avg / 171max"
  source?: string; // e.g. "strava"
  route?: string; // e.g. "runs/2026-02-19.gpx"
  healthkitUuid?: string; // HK workout UUID for dedup
  healthkitSource?: string; // e.g. "Garmin Connect"
  calories?: string; // e.g. "342kcal"
  avgHeartRate?: string; // e.g. "152bpm"
  maxHeartRate?: string; // e.g. "171bpm"
  syncedToHealthkit?: string; // "true" if exported
  syncedAt?: string; // ISO timestamp of last sync
  [key: string]: string | undefined;
}

export interface ExerciseLog {
  name: string;
  sets: SetLog[];
}

export interface SetLog {
  weight?: number;
  unit?: "kg" | "lbs" | "bw";
  reps?: number;
  rpe?: number;
  warmup?: boolean;
  note?: string;
  duration?: string; // for timed exercises
  distance?: string; // for cardio exercises (e.g. "5km")
}

// ── Exercise Database Types ──

export type MuscleGroup =
  | "chest"
  | "back"
  | "shoulders"
  | "biceps"
  | "triceps"
  | "forearms"
  | "quads"
  | "hamstrings"
  | "glutes"
  | "calves"
  | "core"
  | "traps"
  | "lats"
  | "rear-delts"
  | "front-delts"
  | "side-delts";

export type Equipment =
  | "barbell"
  | "dumbbell"
  | "cable"
  | "machine"
  | "bodyweight"
  | "kettlebell"
  | "band"
  | "bench"
  | "squat-rack"
  | "pull-up-bar"
  | "dip-bars"
  | "ez-bar"
  | "smith-machine"
  | "trap-bar";

export type ExerciseType = "compound" | "isolation" | "cardio" | "timed";

export interface Exercise {
  id: string;
  name: string;
  type: ExerciseType;
  primaryMuscles: MuscleGroup[];
  secondaryMuscles: MuscleGroup[];
  equipment: Equipment[];
  variants?: string[];
  videoId?: string;
  custom?: boolean;
  aliases?: string[];
}

// ── Gym Profile Types ──

export interface GymProfile {
  name: string;
  equipment: Equipment[];
}

// ── Stats Types ──

export interface PersonalRecord {
  exercise: string;
  weight: number;
  reps: number;
  date: string;
  estimated1RM: number;
}

export interface VolumeEntry {
  date: string;
  totalWeight: number;
  totalSets: number;
  totalReps: number;
}
