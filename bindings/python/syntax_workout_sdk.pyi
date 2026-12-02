"""Type stubs for the ``syntax_workout_sdk`` native extension.

Every function takes a workout as a JSON string in the ``syntax-workout-core``
schema. Malformed JSON raises ``ValueError``.
"""

from typing import Any

def parse_workout(json: str) -> dict[str, Any]:
    """Parse and validate a workout, returning it as a dict.

    Raises ``ValueError`` when the JSON is malformed or the tree is invalid.
    """

def validate_workout(json: str) -> list[str]:
    """Return validation errors as ``"<node_id>: <message>"``; empty when valid."""

def count_sets(json: str) -> int:
    """Count the set (leaf) nodes in the workout tree."""

def to_json(json: str) -> str:
    """Round-trip the workout through the Rust types and return pretty JSON."""
