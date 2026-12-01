#!/usr/bin/env python3
"""Build the standard exercise catalog and export its illustrated subset."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parent
UPSTREAM = Path.home() / "dev/syntax-upstream"
CATALOG = ROOT / "exercise-catalog.json"
CHECKSUM = ROOT / "catalog.sha256"
NOTICE_START = "<!-- BEGIN SYNTAX EXERCISE CATALOG -->"
NOTICE_END = "<!-- END SYNTAX EXERCISE CATALOG -->"
KEY = re.compile(r"[a-z0-9]+(?:-[a-z0-9]+)*")
IOS_FRAME = re.compile(r"ex-([a-z0-9-]+)-[123]\.imageset")
ANDROID_FRAME = re.compile(r"ex-([a-z0-9-]+)-[123]\.svg")

GROUPS = {
    "chest": "chest",
    **dict.fromkeys("lats upper-back lower-back traps".split(), "back"),
    **dict.fromkeys("front-delts side-delts rear-delts neck".split(), "shoulders"),
    **dict.fromkeys("quads hamstrings glutes calves adductors abductors hip-flexors".split(), "legs"),
    **dict.fromkeys("biceps triceps forearms".split(), "arms"),
    **dict.fromkeys("core obliques".split(), "core"),
}
MUSCLES = {
    "abdominals": ["core"], "back": ["upper-back"], "cardio": [],
    "grip": ["forearms"], "groin": ["adductors"], "hips": ["hip-flexors"],
    "legs": ["quads", "glutes"], "middle-back": ["upper-back"], "mobility": [],
    "posterior-chain": ["glutes", "hamstrings"], "quadriceps": ["quads"],
    "shoulders": ["front-delts"],
}
EQUIPMENT = {
    "body only": "bodyweight", "kettlebells": "kettlebell", "bands": "resistance band",
    "exercise ball": "stability ball", "e-z curl bar": "ez-bar",
}
CATEGORY_TAG = {
    "stretching": "stretching", "olympic weightlifting": "olympic",
    "powerlifting": "powerlifting", "plyometrics": "plyometrics", "strongman": "strongman",
}
TYPES = {"strength", "cardio", "timed"}
MODES = {
    "weight_reps", "bodyweight", "assisted_bodyweight", "weighted_bodyweight",
    "duration", "distance_duration",
}


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON property: {key}")
        result[key] = value
    return result


def reject_constant(value):
    raise ValueError(f"invalid JSON constant: {value}")


def parse_json(contents):
    return json.loads(contents, object_pairs_hook=unique_object, parse_constant=reject_constant)


def read_json(path):
    return parse_json(path.read_bytes())


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode()


def name_key(name):
    return "".join(ch for ch in name.lower() if ch.isalnum())


def identifier(name):
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")


def muscle_tokens(labels):
    tokens = []
    for label in labels:
        token = identifier(label)
        tokens.extend(MUSCLES.get(token, [token]))
    return list(dict.fromkeys(tokens))


def source_json(root, source):
    return parse_json(subprocess.check_output(
        ["git", "-C", str(root), "show", f"{source['commit']}:{source['file']}"]
    ))


def exercise(name, equipment, primary, secondary, mode, *, kind=None, group=None,
             illustration=None, instructions=(), tags=()):
    primary = muscle_tokens(primary)
    secondary = [token for token in muscle_tokens(secondary) if token not in primary]
    equipment = equipment.lower()
    row = {
        "id": identifier(name),
        "name": name,
        "type": kind or ("timed" if mode == "duration" else
                         "cardio" if mode == "distance_duration" else "strength"),
        "primary": primary,
        "secondary": secondary,
        "equipment": EQUIPMENT.get(equipment, equipment),
        "group": group or GROUPS[primary[0]],
        "illustration": illustration,
        "trackingMode": mode,
    }
    if instructions:
        row["instructions"] = list(instructions)
    if tags:
        row["tags"] = list(tags)
    return row


def guide_mode(row):
    mode = row["exerciseType"]
    if mode == "weight_reps" and row["slug"].startswith("weighted-") and row["equipment"] == "Bodyweight":
        return "weighted_bodyweight"
    return "bodyweight" if mode == "bodyweight_reps" else mode


def legacy_mode(row, guide):
    if guide:
        return guide_mode(guide)
    if row["type"] == "timed":
        return "duration"
    if row["type"] == "cardio":
        return "distance_duration"
    return "bodyweight" if row["equipment"] in {"bodyweight", "dip bars", "pull-up bar", "ab wheel"} else "weight_reps"


def guide_equipment(row):
    name = row["name"]
    equipment = row["equipment"]
    if name.startswith("Smith Machine "):
        return "smith machine"
    if row["slug"] == "ez-bar-curl":
        return "ez-bar"
    if equipment == "Cardio":
        return {
            "rowing": "rowing machine", "skierg": "ski ergometer", "cycling": "bicycle",
            "elliptical": "elliptical", "stairs": "stair climber", "stair-climber": "stair climber",
            "jump-rope": "jump rope", "assault-bike": "air bike",
            "treadmill-incline-walk": "treadmill", "battle-ropes": "battle ropes",
        }.get(row["slug"], "bodyweight")
    return equipment


def db_entry(row):
    name = row["name"].strip()
    primary = row["primaryMuscles"]
    secondary = row["secondaryMuscles"]
    equipment = row["equipment"] or "other"
    if name.startswith("Smith Machine "):
        equipment = "smith machine"
    category = row["category"]
    tag = CATEGORY_TAG.get(category)
    key = name_key(name)
    if category == "stretching":
        mode = "duration"
    elif category == "cardio":
        mode = "distance_duration" if equipment == "machine" or any(
            word in key for word in ("run", "walk", "cycle", "bicycl", "swim", "row")
        ) else "duration"
    elif "weighted" in key and equipment == "body only":
        mode = "weighted_bodyweight"
    elif "assisted" in key and equipment in {"machine", "bands"}:
        mode = "assisted_bodyweight"
    else:
        mode = "bodyweight" if equipment == "body only" else "weight_reps"
    instructions = [re.sub(r"\s+", " ", step).strip() for step in row["instructions"] if step.strip()]
    # Preserve the source wording and complete steps. Omit instruction sets that
    # cannot fit without dropping steps or keeping a single paragraph.
    if not 2 <= len(instructions) <= 4 or max(map(len, instructions)) > 320:
        instructions = []
    return exercise(name, equipment, primary, secondary, mode,
                    kind="cardio" if category == "cardio" else None,
                    instructions=instructions, tags=[tag] if tag else [])


def merge(legacy, guide, db, config):
    by_slug = {row["slug"]: row for row in guide}
    rows = {}
    names = {}

    def add(row):
        key = name_key(row["name"])
        if key in names or row["id"] in rows:
            raise ValueError(f"duplicate canonical name: {row['name']}")
        rows[row["id"]] = row
        names[key] = row

    used = set()
    for row in legacy:
        name = row["name"]
        slug = config["illustrationCorrections"].get(name, row.get("illustration"))
        reference = by_slug[slug] if slug else None
        primary, secondary = row["primary"], row["secondary"]
        if name == "Deadlift":
            primary = ["glutes", "hamstrings", "lower-back"]
        add(exercise(name, row["equipment"], primary, secondary, legacy_mode(row, reference),
                     kind=row["type"], group=row["group"], illustration=slug))
        if reference:
            used.add(slug)
            reference_key = name_key(reference["name"])
            if reference_key not in names:
                owner = names[name_key(name)]
                names[reference_key] = owner
                owner.setdefault("aliases", []).append(reference["name"])

    for entry in guide:
        slug = entry["slug"]
        if slug in used:
            continue
        name = config["guideNames"].get(slug, entry["name"])
        primary = entry["primaryMuscle"]
        secondary = entry["secondaryMuscles"]
        if primary == "Mobility":
            primary = config["guideMobilityMuscles"][slug]
        mode = guide_mode(entry)
        tags = ["stretching", "mobility"] if entry["isStretch"] else []
        kind = "cardio" if entry["equipment"] == "Cardio" else None
        add(exercise(name, guide_equipment(entry), [primary], secondary, mode,
                     kind=kind, illustration=slug, tags=tags))

    for entry in config["exercises"]:
        add(exercise(entry["name"], entry["equipment"], entry["primary"], entry["secondary"],
                     entry["trackingMode"], instructions=entry["instructions"]))

    for canonical, aliases in config["aliases"].items():
        row = names[name_key(canonical)]
        for alias in aliases:
            key = name_key(alias)
            if key in names and names[key] is not row:
                raise ValueError(f"conflicting alias: {alias}")
            if key not in names:
                names[key] = row
                row.setdefault("aliases", []).append(alias)

    for name, steps in config["instructions"].items():
        names[name_key(name)]["instructions"] = steps

    for tag, tagged_names in config["tags"].items():
        for name in tagged_names:
            names[name_key(name)].setdefault("tags", []).append(tag)

    for entry in sorted(db, key=lambda row: (row["name"].casefold(), row["id"])):
        row = db_entry(entry)
        key = name_key(row["name"])
        canonical = config.get("databaseMatches", {}).get(entry["id"])
        if canonical is not None:
            existing = names[name_key(canonical)]
            if key in names and names[key] is not existing:
                raise ValueError(f"conflicting database match: {entry['id']}")
            if key not in names:
                existing.setdefault("aliases", []).append(row["name"])
                names[key] = existing
        else:
            existing = names.get(key) or rows.get(row["id"])
        if existing is None:
            add(row)
        elif row["equipment"] == existing["equipment"] and row.get("instructions"):
            existing.setdefault("instructions", row["instructions"])

    return {"version": 1, "exercises": sorted(rows.values(), key=lambda row: row["id"])}


def validate_catalog(data, legacy):
    if not isinstance(data, dict) or type(data.get("version")) is not int or data["version"] < 1:
        raise ValueError("version must be a positive integer")
    if not isinstance(data.get("exercises"), list):
        raise ValueError("exercises must be an array")
    ids, owners, exact_names = set(), {}, set()
    for row in data["exercises"]:
        if not isinstance(row, dict):
            raise ValueError("exercise must be an object")
        name = row["name"]
        id_ = row.get("id")
        if not isinstance(id_, str) or not KEY.fullmatch(id_) or id_ in ids:
            raise ValueError(f"invalid or duplicate id: {id_}")
        if not isinstance(name, str) or not name_key(name):
            raise ValueError(f"invalid name: {name}")
        ids.add(id_)
        exact_names.add(name)
        if row["type"] not in TYPES or row["group"] not in GROUPS.values():
            raise ValueError(f"{name}: invalid type or group")
        if not isinstance(row["equipment"], str) or not row["equipment"].strip():
            raise ValueError(f"{name}: invalid equipment")
        for key in ("primary", "secondary"):
            if not isinstance(row[key], list) or any(token not in GROUPS for token in row[key]):
                raise ValueError(f"{name}: invalid muscle list {key}")
            if len(set(row[key])) != len(row[key]) or (key == "primary" and not row[key]):
                raise ValueError(f"{name}: empty primary or duplicate muscles")
        if set(row["primary"]) & set(row["secondary"]):
            raise ValueError(f"{name}: primary and secondary muscles overlap")
        slug = row.get("illustration")
        if slug is not None and (not isinstance(slug, str) or not KEY.fullmatch(slug)):
            raise ValueError(f"{name}: invalid illustration")
        if "trackingMode" in row and row["trackingMode"] not in MODES:
            raise ValueError(f"{name}: invalid trackingMode")
        for field in ("aliases", "instructions", "tags"):
            values = row.get(field, [])
            if not isinstance(values, list) or any(not isinstance(v, str) or not v.strip() for v in values):
                raise ValueError(f"{name}: invalid {field}")
            if field in row and field == "instructions" and not 2 <= len(values) <= 4:
                raise ValueError(f"{name}: instructions must have 2 to 4 steps")
            if field == "tags" and (len(set(values)) != len(values) or
                                    any(not KEY.fullmatch(tag) for tag in values)):
                raise ValueError(f"{name}: invalid or duplicate tags")
        for label in (name, *row.get("aliases", [])):
            key = name_key(label)
            if not key or key in owners:
                raise ValueError(f"duplicate name or alias: {label} ({name}, {owners.get(key)})")
            owners[key] = name
    if missing := {row["name"] for row in legacy} - exact_names:
        raise ValueError(f"missing legacy names: {sorted(missing)}")


def get_frames(data, guide, guide_root, manifest_file):
    slugs = {row["illustration"] for row in data["exercises"] if row.get("illustration")}
    package = (guide_root / manifest_file).parent
    guide_slugs = {row["slug"]: row for row in guide}
    frames = {}
    for slug in sorted(slugs):
        if slug not in guide_slugs:
            raise ValueError(f"{slug}: missing manifest entry")
        by_index = {frame["index"]: frame for frame in guide_slugs[slug]["frames"]}
        if set(by_index) != {1, 2, 3} or len(guide_slugs[slug]["frames"]) != 3:
            raise ValueError(f"{slug}: expected exactly three frames")
        for index, frame in sorted(by_index.items()):
            path = package / frame["path"]
            if (not path.resolve().is_relative_to(package.resolve()) or
                    path.suffix != ".svg" or frame["format"] != "svg" or not path.is_file()):
                raise ValueError(f"{slug}: missing or invalid SVG frame {index}: {path}")
            frames[f"ex-{slug}-{index}"] = path
    return frames


def update_notice(old, source, asset_path):
    block = (
        f"{NOTICE_START}\n"
        f"Exercise catalog metadata includes Free Exercise DB (Unlicense).\n"
        f"{source['free-exercise-db']['url']}/tree/{source['free-exercise-db']['commit']}\n\n"
        f"{asset_path} contains unmodified SVG frames from Workout Guide by Bryl Lim,\n"
        "adapted from Everkinetic (https://github.com/everkinetic/data).\n"
        "The SVG frames are licensed under CC BY-SA 4.0.\n"
        "https://creativecommons.org/licenses/by-sa/4.0/\n"
        "The pinned manifest records the original source and changes for each frame.\n"
        f"{source['workout-guide']['url']}/blob/{source['workout-guide']['commit']}/{source['workout-guide']['file']}\n"
        f"{NOTICE_END}\n"
    )
    if NOTICE_START in old or NOTICE_END in old:
        start = old.find(NOTICE_START)
        end = old.find(NOTICE_END)
        if start < 0 or end < start or old.count(NOTICE_START) != 1 or old.count(NOTICE_END) != 1:
            raise ValueError("invalid existing exercise catalog NOTICE markers")
        return old[:start] + block.rstrip("\n") + old[end + len(NOTICE_END):]
    return (old.rstrip() + "\n\n" if old.strip() else "") + block


def export(root, platform, contents, frames, sources):
    if platform == "ios":
        project = root / "SyntaxApp"
        catalog = project / "Catalog/exercise-catalog.json"
        assets = project / "Assets.xcassets/Exercises"
        suffix, pattern = ".imageset", IOS_FRAME
    else:
        project = root / "app/src/main"
        catalog = project / "assets/exercise-catalog.json"
        assets = project / "assets/exercises"
        suffix, pattern = ".svg", ANDROID_FRAME
    if not project.is_dir():
        raise ValueError(f"missing {platform} project directory: {project}")
    notice = root / "NOTICE"
    for path in (catalog, assets, notice):
        if not path.resolve().is_relative_to(root.resolve()) or path.is_symlink():
            raise ValueError(f"unsafe export path: {path}")
    notice_text = update_notice(
        notice.read_text(encoding="utf-8") if notice.exists() else "",
        sources, assets.relative_to(root).as_posix(),
    )
    targets = {f"{name}{suffix}": source for name, source in frames.items()}
    existing = [path for path in assets.iterdir() if pattern.fullmatch(path.name)] if assets.exists() else []
    if any(path.is_symlink() or not (path.is_dir() if platform == "ios" else path.is_file()) for path in existing):
        raise ValueError("unexpected file type in managed exercise assets")
    if platform == "ios":
        for path in existing:
            frame = f"frame-{path.stem[-1]}.svg"
            for item in path.iterdir():
                if item.name not in {"Contents.json", frame} or item.is_symlink() or not item.is_file():
                    raise ValueError(f"unexpected file in managed image set: {item}")
    print(f"{platform}: {len(existing)} managed frames before export, "
          f"{len(targets)} after, {sum(path.name not in targets for path in existing)} obsolete")
    assets.mkdir(parents=True, exist_ok=True)
    for filename, source in targets.items():
        dest = assets / filename
        if platform == "ios":
            dest.mkdir(exist_ok=True)
            svg = f"frame-{dest.stem[-1]}.svg"
            (dest / "Contents.json").write_bytes(json_bytes({
                "images": [{"filename": svg, "idiom": "universal"}],
                "info": {"author": "xcode", "version": 1},
                "properties": {
                    "preserves-vector-representation": True,
                    "template-rendering-intent": "template",
                },
            }))
            dest /= svg
        shutil.copyfile(source, dest)
    for path in existing:
        if path.name not in targets:
            if platform == "ios":
                shutil.rmtree(path)
            else:
                path.unlink()
    catalog.parent.mkdir(parents=True, exist_ok=True)
    catalog.write_bytes(contents)
    notice.write_text(notice_text, encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--check", action="store_true")
    action.add_argument("--export-ios", type=Path)
    action.add_argument("--export-android", type=Path)
    parser.add_argument("--workout-guide-dir", type=Path, default=UPSTREAM / "workout-guide")
    parser.add_argument("--free-exercise-db-dir", type=Path, default=UPSTREAM / "free-exercise-db")
    args = parser.parse_args()

    sources = read_json(ROOT / "sources.lock.json")
    legacy_path = ROOT / sources["legacy"]["file"]
    if hashlib.sha256(legacy_path.read_bytes()).hexdigest() != sources["legacy"]["sha256"]:
        raise ValueError("legacy source checksum mismatch")
    legacy = read_json(legacy_path)["exercises"]
    guide = source_json(args.workout_guide_dir, sources["workout-guide"])
    if args.check or args.export_ios or args.export_android:
        contents = CATALOG.read_bytes()
        checksum = hashlib.sha256(contents).hexdigest()
        if CHECKSUM.read_text(encoding="utf-8") != f"{checksum}  {CATALOG.name}\n":
            raise ValueError("catalog.sha256 does not match the catalog")
        data = parse_json(contents)
    else:
        db = source_json(args.free_exercise_db_dir, sources["free-exercise-db"])
        data = merge(legacy, guide, db, read_json(ROOT / "curated_additions.json"))
        contents = json_bytes(data)
        checksum = hashlib.sha256(contents).hexdigest()
    validate_catalog(data, legacy)
    frames = get_frames(data, guide, args.workout_guide_dir, sources["workout-guide"]["file"])
    if args.export_ios:
        export(args.export_ios, "ios", contents, frames, sources)
    elif args.export_android:
        export(args.export_android, "android", contents, frames, sources)
    elif not args.check:
        CATALOG.write_bytes(contents)
        CHECKSUM.write_text(f"{checksum}  {CATALOG.name}\n", encoding="utf-8")
    print(f"{len(data['exercises'])} exercises, {len(frames) // 3} illustrated slugs, sha256 {checksum}")


if __name__ == "__main__":
    try:
        main()
    except (KeyError, OSError, TypeError, ValueError, subprocess.CalledProcessError) as exc:
        sys.exit(f"catalog: {exc}")
