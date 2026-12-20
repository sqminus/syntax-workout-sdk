#!/usr/bin/env bash
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
"$HERE/build-android.sh"
cd "$HERE/dist"

check_elf() {
  local library="$1" machine="$2" description
  description=$(LC_ALL=C file -b "$library")
  if [[ "$description" != "ELF 64-bit LSB shared object, $machine,"* ]]; then
    echo "Expected a 64-bit $machine ELF shared library at $library. Found: $description" >&2
    exit 1
  fi
}

check_elf jniLibs/arm64-v8a/libsyntax_workout_uniffi.so 'ARM aarch64'
check_elf jniLibs/x86_64/libsyntax_workout_uniffi.so x86-64

kotlin=kotlin/com/yuanjiasu/syntax/sdk/syntax_workout_uniffi.kt
check_kotlin() {
  if ! grep -Eq "$1" "$kotlin"; then
    echo "Missing Kotlin declaration in $kotlin: $1" >&2
    exit 1
  fi
}

check_kotlin '^package com\.yuanjiasu\.syntax\.sdk$'
for function in applyCommand editHeading nextPlannedEntry parseDocument probePanicIsInternal \
  querySchedule rescheduleEntry writeGoals writeRoutine writeSchedule; do
  check_kotlin '^[[:space:]]*@Throws\(BoundaryException::class\)[[:space:]]+fun `'"$function"'`\('
done
for function in goalSlug readGoals readPlan readSchedule; do
  check_kotlin '[[:space:]]fun `'"$function"'`\('
done
for type in ApplyResult CardioLoadView DiagnosticRecord DocumentView ExerciseRecord \
  GoalRecord GoalsView HeadingView IssueRecord MetadataRecord PlanExercise PlanView \
  RoutineWrite ScheduleEntryRecord ScheduleView SetRecord SetSpec; do
  check_kotlin "^data class $type[[:space:]]*\("
done
for field in '`id`: kotlin.String?' '`start`: kotlin.String?' '`duration`: kotlin.UInt?'; do
  if ! sed -n '/^data class ScheduleEntryRecord (/,/^)/p' "$kotlin" | grep -Fq "var $field = null"; then
    echo "Missing nullable schedule field: $field" >&2
    exit 1
  fi
done
for type in EditabilityView GoalStatusView MassUnitSpec ScheduleStatusView SetLabelView \
  SetUnitView; do
  check_kotlin "^enum class $type[[:space:]]*[{(]"
done
for type in BoundaryException HeadingEdit SetBodyView WorkoutCommand; do
  check_kotlin "^sealed class $type([[:space:]:({]|$)"
done
for edit in AppendExercises RenameExercise RemoveEmptyExercise RenameWorkout SetDuration; do
  check_kotlin '^[[:space:]]+data class '"$edit"'[[:space:]]*\('
done

if [[ $(grep -Ec '^[[:space:]]+val `errorMessage`: kotlin\.String$' "$kotlin") -ne 2 ]]; then
  echo "Expected both BoundaryException message payloads to be named errorMessage." >&2
  exit 1
fi

shasum -a 256 -c artifact.sha256
