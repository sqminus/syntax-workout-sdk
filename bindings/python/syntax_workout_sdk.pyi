"""Type stubs for the ``syntax_workout_sdk`` native extension.

Every function takes a workout as a JSON string in the ``syntax-workout-core``
schema. Malformed JSON raises ``ValueError``.
"""

from typing import Any, Optional, TypedDict


class ExerciseStats(TypedDict):
    """Aggregated stats for all sets under one exercise name."""

    name: str
    sets: int
    reps: int
    volume_kg: float
    estimated_1rm: Optional[float]


class TreeStats(TypedDict):
    """Combined stats for a workout tree computed in a single pass."""

    total_sets: int
    total_reps: int
    total_volume_kg: float
    exercises: list[ExerciseStats]


def parse_workout(json: str) -> dict[str, Any]:
    """Parse and validate a workout, returning it as a dict.

    Raises ``ValueError`` when the JSON is malformed or the tree is invalid.
    """

def validate_workout(json: str) -> list[str]:
    """Return validation errors as ``"<node_id>: <message>"``; empty when valid."""

def count_sets(json: str) -> int:
    """Count the set (leaf) nodes in the workout tree."""

def compute_tree_stats(json: str) -> TreeStats:
    """Compute sets, reps, volume (kg), and per-exercise estimated 1RM in one pass."""

def to_json(json: str) -> str:
    """Round-trip the workout through the Rust types and return pretty JSON."""
