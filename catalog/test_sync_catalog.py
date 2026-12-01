import copy
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from catalog import sync_catalog as catalog


class CatalogTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.sources = catalog.read_json(catalog.ROOT / "sources.lock.json")
        cls.legacy = catalog.read_json(catalog.ROOT / cls.sources["legacy"]["file"])["exercises"]
        cls.data = catalog.read_json(catalog.CATALOG)

    def test_catalog_retains_legacy_names_and_corrections(self):
        catalog.validate_catalog(self.data, self.legacy)
        rows = {row["name"]: row for row in self.data["exercises"]}
        self.assertEqual(len(self.legacy), 80)
        self.assertLessEqual({row["name"] for row in self.legacy}, rows.keys())
        self.assertGreaterEqual(len(rows), 850)
        self.assertEqual(rows["Machine Shoulder Press"]["illustration"], "machine-shoulder-press")
        self.assertIsNone(rows["Machine Hip Thrust"]["illustration"])
        self.assertEqual(sum("hyrox" in row.get("tags", []) for row in rows.values()), 8)
        illustrated = [row["illustration"] for row in rows.values() if row["illustration"]]
        self.assertEqual(len(illustrated), 302)
        self.assertEqual(len(set(illustrated)), 302)
        checksum = hashlib.sha256(catalog.CATALOG.read_bytes()).hexdigest()
        self.assertEqual(catalog.CHECKSUM.read_text(), f"{checksum}  {catalog.CATALOG.name}\n")
        self.assertTrue(all("images" not in row for row in rows.values()))

    def test_schema_rejects_conflicts(self):
        data = copy.deepcopy(self.data)
        duplicate = data["exercises"][0].copy()
        duplicate["id"] += "-duplicate"
        duplicate["name"] = "Unique Name"
        duplicate["aliases"] = [data["exercises"][0]["name"].upper().replace("-", " ")]
        data["exercises"].append(duplicate)
        with self.assertRaisesRegex(ValueError, "duplicate name or alias"):
            catalog.validate_catalog(data, self.legacy)
        duplicate["id"] = data["exercises"][0]["id"]
        with self.assertRaisesRegex(ValueError, "duplicate id"):
            catalog.validate_catalog(data, self.legacy)

    def test_frame_manifest_validation_and_exports(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            guide = root / "guide"
            (guide / "assets").mkdir(parents=True)
            manifest = [{
                "slug": "bench-press",
                "frames": [
                    {"index": i, "format": "svg", "path": f"assets/frame-{i}.svg"}
                    for i in range(1, 4)
                ],
            }]
            data = {"exercises": [{"illustration": "bench-press"}, {"illustration": None}]}
            with self.assertRaisesRegex(ValueError, "missing or invalid SVG frame"):
                catalog.get_frames(data, manifest, guide, "manifest.json")
            for frame in manifest[0]["frames"]:
                (guide / frame["path"]).write_text('<svg xmlns="http://www.w3.org/2000/svg"/>')
            frames = catalog.get_frames(data, manifest, guide, "manifest.json")
            self.assertEqual(set(frames), {f"ex-bench-press-{i}" for i in range(1, 4)})

            project = root / "ios"
            assets = project / "SyntaxApp/Assets.xcassets/Exercises"
            orphan = assets / "ex-old-1.imageset"
            orphan.mkdir(parents=True)
            unrelated = assets / "logo.imageset"
            unrelated.mkdir()
            (orphan / "frame-1.svg").touch()
            notice = project / "NOTICE"
            notice.write_text("Original notice\n")
            contents = catalog.json_bytes(data)
            catalog.export(project, "ios", contents, frames, self.sources)
            first_notice = notice.read_text()
            catalog.export(project, "ios", contents, frames, self.sources)
            self.assertEqual(notice.read_text(), first_notice)
            self.assertIn("Original notice", first_notice)
            self.assertIn(self.sources["workout-guide"]["commit"], first_notice)
            self.assertFalse(orphan.exists())
            self.assertTrue(unrelated.exists())
            self.assertEqual((project / "SyntaxApp/Catalog/exercise-catalog.json").read_bytes(), contents)
            for name, source in frames.items():
                image_set = assets / f"{name}.imageset"
                metadata = json.loads((image_set / "Contents.json").read_bytes())
                self.assertEqual(metadata["properties"], {
                    "preserves-vector-representation": True, "template-rendering-intent": "template",
                })
                self.assertEqual((image_set / metadata["images"][0]["filename"]).read_bytes(), source.read_bytes())

            project = root / "android"
            assets = project / "app/src/main/assets/exercises"
            assets.mkdir(parents=True)
            (assets / "ex-old-1.svg").touch()
            (assets / "logo.svg").touch()
            catalog.export(project, "android", contents, frames, self.sources)
            self.assertEqual((assets.parent / "exercise-catalog.json").read_bytes(), contents)
            self.assertEqual({item.name for item in assets.iterdir()},
                             {"logo.svg", *(f"{name}.svg" for name in frames)})
            for name, source in frames.items():
                self.assertEqual((assets / f"{name}.svg").read_bytes(), source.read_bytes())
            self.assertIn("CC BY-SA 4.0", (project / "NOTICE").read_text())


if __name__ == "__main__":
    unittest.main()
