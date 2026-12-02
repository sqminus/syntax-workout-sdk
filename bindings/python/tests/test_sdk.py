import json
from pathlib import Path
import pytest
import syntax_workout_sdk

EXAMPLES_DIR = Path(__file__).parent.parent.parent.parent / "examples"


def read_example(path: str) -> str:
    return (EXAMPLES_DIR / path).read_text()


def test_parse_straight_sets():
    data = read_example("strength/straight-sets.json")
    result = syntax_workout_sdk.parse_workout(data)
    assert result["sport"] == "strength"
    assert result["root"]["name"] == "Push Day A"


def test_validate_supersets():
    data = read_example("strength/supersets.json")
    errors = syntax_workout_sdk.validate_workout(data)
    assert errors == []


def test_count_sets():
    data = read_example("strength/straight-sets.json")
    count = syntax_workout_sdk.count_sets(data)
    assert count == 3


def test_round_trip():
    data = read_example("strength/straight-sets.json")
    result_json = syntax_workout_sdk.to_json(data)
    result = json.loads(result_json)
    original = json.loads(data)
    assert result["id"] == original["id"]
    assert result["version"] == original["version"]


def test_invalid_json():
    with pytest.raises(ValueError, match="parse error"):
        syntax_workout_sdk.parse_workout("not json")


def test_all_examples_parse():
    """Every example file must parse and validate without errors."""
    for example in sorted(EXAMPLES_DIR.rglob("*.json")):
        data = example.read_text()
        errors = syntax_workout_sdk.validate_workout(data)
        assert errors == [], f"{example.name}: {errors}"


def test_type_stub_matches_module():
    import ast

    stub = Path(__file__).parent.parent / "syntax_workout_sdk.pyi"
    tree = ast.parse(stub.read_text())
    stubbed = {node.name for node in tree.body if isinstance(node, ast.FunctionDef)}
    exported = {
        name
        for name in dir(syntax_workout_sdk)
        if not name.startswith("_") and callable(getattr(syntax_workout_sdk, name))
    }
    assert stubbed == exported
