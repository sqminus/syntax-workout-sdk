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


def test_compute_tree_stats_straight_sets():
    data = read_example("strength/straight-sets.json")
    stats = syntax_workout_sdk.compute_tree_stats(data)
    assert set(stats.keys()) == {
        "total_sets",
        "total_reps",
        "total_volume_kg",
        "exercises",
    }
    assert stats["total_sets"] == 3
    assert stats["total_reps"] == 14
    assert stats["total_volume_kg"] == pytest.approx(1120.0, abs=0.01)

    assert len(stats["exercises"]) == 1
    bench = stats["exercises"][0]
    assert set(bench.keys()) == {
        "name",
        "sets",
        "reps",
        "volume_kg",
        "estimated_1rm",
    }
    assert bench["name"] == "Bench Press"
    assert bench["sets"] == 3
    assert bench["reps"] == 14
    assert bench["volume_kg"] == pytest.approx(1120.0, abs=0.01)
    assert bench["estimated_1rm"] == pytest.approx(93.333, abs=0.01)


def test_compute_tree_stats_supersets():
    data = read_example("strength/supersets.json")
    stats = syntax_workout_sdk.compute_tree_stats(data)
    assert stats["total_sets"] == 4
    assert stats["total_reps"] == 44
    assert stats["total_volume_kg"] == pytest.approx(1200.0, abs=0.01)
    assert [ex["name"] for ex in stats["exercises"]] == ["DB Row", "Incline Press"]


def test_compute_tree_stats_endurance():
    data = read_example("endurance/easy-run.json")
    stats = syntax_workout_sdk.compute_tree_stats(data)
    assert stats["total_sets"] == 1
    assert stats["total_reps"] == 0
    assert stats["total_volume_kg"] == pytest.approx(0.0, abs=0.01)
    assert len(stats["exercises"]) == 1
    assert stats["exercises"][0]["estimated_1rm"] is None


def test_compute_tree_stats_invalid_json():
    with pytest.raises(ValueError, match="parse error"):
        syntax_workout_sdk.compute_tree_stats("not json")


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


def test_binding_parity_with_node_and_core():
    import re

    repo_root = Path(__file__).parent.parent.parent.parent
    napi_src = (repo_root / "bindings" / "napi" / "src" / "lib.rs").read_text()
    napi_fns = set(re.findall(r"#\[napi\]\s*pub fn (\w+)\s*\(", napi_src))
    assert napi_fns, "failed to parse #[napi] exports from bindings/napi/src/lib.rs"

    exported = {
        name
        for name in dir(syntax_workout_sdk)
        if not name.startswith("_") and callable(getattr(syntax_workout_sdk, name))
    }

    missing_in_python = sorted(napi_fns - exported)
    assert not missing_in_python, (
        "Python binding is missing function(s) exported by Node (bindings/napi/src/lib.rs): "
        f"{missing_in_python}. Export them in bindings/python/src/lib.rs and "
        "bindings/python/syntax_workout_sdk.pyi."
    )

    python_only_allowed = {"to_json"}
    unexpected_in_python = sorted((exported - napi_fns) - python_only_allowed)
    assert not unexpected_in_python, (
        "Python binding exports function(s) missing from Node (bindings/napi/src/lib.rs): "
        f"{unexpected_in_python}. Export them in bindings/napi/src/lib.rs or document why "
        "they are Python-only."
    )
