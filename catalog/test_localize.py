import contextlib
import copy
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

from catalog import localize


class CatalogLocaleTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.source = localize.ROOT / "exercise-catalog.json"
        cls.rows = localize.catalog(cls.source)
        cls.chinese = localize.load(localize.ROOT / "locales/zh-Hans.json")

    def test_all_sources_and_search_examples(self):
        for path in sorted((localize.ROOT / "locales").glob("*.json")):
            with self.subTest(locale=path.stem):
                localize.validate(localize.load(path), path.stem, self.rows)
        collisions = localize.validate(self.chinese, "zh-Hans", self.rows)
        for term, ids in collisions.items():
            self.assertEqual(ids, localize.REVIEWED_AMBIGUITIES["zh-Hans"][term])
        self.assertEqual(collisions["俯身划船"], ["barbell-row", "dumbbell-row"])
        bench = self.chinese["exercises"]["bench-press"]
        self.assertEqual(bench["name"], "卧推")
        self.assertIn("平板卧推", bench["aliases"])

    def test_variants_keep_search_terms_and_identify_equipment_or_position(self):
        entries = self.chinese["exercises"]
        for key, cue, alias in [
            ("reverse-barbell-curl", "掌心向下", "反握杠铃弯举"),
            ("muscle-up", "吊环", "双力臂"),
            ("physioball-hip-bridge", "上背靠球", "健身球臀桥"),
            ("kettlebell-thruster", "双壶铃", "壶铃深蹲推举"),
            ("cable-chest-press", "坐姿", "绳索推胸"),
            ("dumbbell-row", "单臂", "哑铃划船"),
        ]:
            with self.subTest(key=key):
                self.assertIn(cue, entries[key]["name"])
                self.assertIn(alias, entries[key]["aliases"])

    def test_legacy_aliases_are_checked_even_on_untranslated_rows(self):
        rows = self.rows.copy()
        # Extra alias in the existing mobile catalog, absent from the SDK source.
        key = "machine-shoulder-press"
        rows[key] = {**rows[key], "aliases": [*rows[key]["aliases"], "器械肩推"]}
        collisions = localize.validate(self.chinese, "zh-Hans", rows)
        for term, ids in collisions.items():
            self.assertEqual(ids, localize.REVIEWED_AMBIGUITIES["zh-Hans"][term])
        wrong_id = "machine-shoulder-military-press"
        pack = copy.deepcopy(self.chinese)
        pack["exercises"][wrong_id] = {"name": pack["exercises"].pop(key)["name"]}
        pack["exercises"][wrong_id]["aliases"] = ["Ｂｅｎｃｈ　Press", "杠铃卧推"]
        conflicts = localize.validate(pack, "zh-Hans", rows)
        self.assertEqual(conflicts["器械肩推"], sorted([key, wrong_id]))
        for term in ("bench press", "杠铃卧推"):
            self.assertEqual(conflicts[term], ["bench-press", wrong_id])

    def test_chinese_sample_coverage_and_labels(self):
        entries = self.chinese["exercises"]
        self.assertGreaterEqual(len(entries), 350)
        for key, label in {
            "incline-dumbbell-press": "上斜哑铃卧推",
            "chin-up": "反手引体向上",
            "sumo-deadlift": "相扑硬拉",
            "seated-leg-curl": "坐姿腿弯举",
            "lying-leg-curl": "俯卧腿弯举",
            "run": "跑步",
            "machine-shoulder-press": "器械肩推",
            "standing-leg-curl": "站姿腿弯举",
            "smith-machine-incline-bench-press": "史密斯上斜卧推",
            "smith-machine-decline-press": "史密斯下斜卧推",
            "neutral-grip-pull-up": "对握引体向上",
            "weighted-chin-up": "负重反手引体向上",
            "single-leg-romanian-deadlift": "单腿罗马尼亚硬拉",
            "dumbbell-romanian-deadlift": "哑铃罗马尼亚硬拉",
        }.items():
            self.assertEqual(entries[key]["name"], label)
        translated_steps = {k for k, e in entries.items() if "instructions" in e}
        self.assertLessEqual({
            "plank", "dumbbell-curl", "push-up", "farmers-carry", "bodyweight-squat",
            "machine-hip-thrust", "rowing", "incline-push-up", "paused-bench-press",
            "machine-shoulder-press", "paused-squat", "sled-push", "sled-pull",
        }, translated_steps)
        for key in self.rows:
            with self.subTest(exercise=key):
                row = self.rows[key]
                terms = self.chinese["terms"]
                self.assertIn("group." + row["group"], terms)
                self.assertIn("equipment." + row["equipment"], terms)
                for muscle in row["primary"] + row["secondary"]:
                    self.assertIn("muscle." + muscle, terms)

    def test_duplicate_keys_and_catalog_ids(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "input.json"
            path.write_text('{"terms":{"x":"a","x":"b"}}')
            with self.assertRaisesRegex(ValueError, "duplicate JSON key"):
                localize.load(path)
            path.write_bytes(localize.compact({"exercises": [self.rows["bench-press"]] * 2}))
            with self.assertRaisesRegex(ValueError, "duplicate catalog ID"):
                localize.catalog(path)

    def test_invalid_metadata_or_collections(self):
        for field, value in [
            ("schema", 2), ("schema", True), ("schema", 1.0), ("locale", "zh-Hant"),
            ("extra", None), ("exercises", {}), ("exercises", []), ("terms", []),
            ("terms", {"group.unknown": "?"}), ("terms", {"group.chest": " "}),
            ("exercises", {"unknown": {"name": "test"}}),
        ]:
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                localize.validate({**self.chinese, field: value}, "zh-Hans", self.rows)
        for tag in ["../foo", "zh_Hans", "zh-hans", "en"]:
            with self.subTest(tag=tag), self.assertRaisesRegex(ValueError, "invalid tag|English"):
                localize.export(Path("does-not-exist"), tag, True)

    def test_invalid_entries_and_stale_steps(self):
        for key, change in [
            ("bench-press", {"name": "　"}), ("bench-press", {"name": 2}),
            ("bench-press", {"aliases": "卧推"}), ("bench-press", {"aliases": []}),
            ("bench-press", {"aliases": ["", 5]}), ("bench-press", {"alias": ["卧推"]}),
            ("bench-press", {"instructions": ["test"]}),
            ("plank", {"instructions": ["短"]}), ("plank", {"instructions": ["a", None]}),
            ("plank", {"sourceInstructionsSha256": "0" * 64}),
        ]:
            with self.subTest(key=key, change=change), self.assertRaises(ValueError):
                pack = copy.deepcopy(self.chinese)
                pack["exercises"][key].update(change)
                localize.validate(pack, "zh-Hans", self.rows)
        for field in ("instructions", "sourceInstructionsSha256"):
            pack = copy.deepcopy(self.chinese)
            del pack["exercises"]["plank"][field]
            with self.assertRaises(ValueError):
                localize.validate(pack, "zh-Hans", self.rows)

    def test_export_and_check(self):
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stdout(io.StringIO()):
            app = Path(directory)
            dest = app / "ios/Syntax/Catalog"
            dest.mkdir(parents=True)
            (app / "sdk").mkdir()
            pin = app / "sdk/syntax-workout-sdk.rev"
            pin.write_bytes(subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=localize.ROOT))
            mobile = dest / self.source.name
            # Different serialization and row order are valid.
            rows = list(reversed(self.rows.values()))
            mobile.write_bytes(localize.compact({"exercises": rows}))
            localize.export(app, "zh-Hans", False)
            localize.export(app, "zh-Hans", True)
            pack = dest / "exercise-l10n-zh-Hans.json"
            manifest = pack.with_suffix(".manifest.json")
            self.assertEqual(localize.load(manifest)["packSha256"], localize.digest(pack.read_bytes()))
            for path in (manifest, pack):
                expected = path.read_bytes()
                path.write_bytes(expected + b" ")
                with self.assertRaisesRegex(ValueError, "out of date"):
                    localize.export(app, "zh-Hans", True)
                self.assertEqual(path.read_bytes(), expected + b" ")
                path.write_bytes(expected)
            data = json.loads(mobile.read_bytes())
            mobile_row = next(row for row in data["exercises"] if row["id"] == "squat")
            mobile_row.setdefault("aliases", []).append("平板卧推")
            mobile.write_bytes(localize.compact(data))
            with self.assertRaisesRegex(ValueError, "review ambiguous label"):
                localize.export(app, "zh-Hans", False)
            mobile_row["aliases"].pop()
            data["exercises"][0]["instructions"] = ["changed"]
            mobile.write_bytes(localize.compact(data))
            with self.assertRaisesRegex(ValueError, "mobile catalog drift"):
                localize.export(app, "zh-Hans", False)
            data["exercises"][0]["name"] += " changed"
            mobile.write_bytes(localize.compact(data))
            with self.assertRaisesRegex(ValueError, "ID/name drift"):
                localize.export(app, "zh-Hans", False)
            pin.write_text("main")
            with self.assertRaisesRegex(ValueError, "invalid SDK pin"):
                localize.export(app, "zh-Hans", False)
