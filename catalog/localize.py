"""Validate and export offline exercise translations without changing the base catalog."""
import argparse
import hashlib
import json
import re
import subprocess
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parent

# WHY: ambiguous labels are safe when clients present every candidate for selection.
REVIEWED_AMBIGUITIES = {
    "zh-Hans": {"俯身划船": ["barbell-row", "dumbbell-row"]},
}


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def load(path):
    return json.loads(path.read_bytes(), object_pairs_hook=unique)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def compact(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()


def catalog(path):
    data = load(path)
    rows = data.get("exercises") if isinstance(data, dict) else None
    require(isinstance(rows, list) and rows, f"invalid catalog: {path}")
    result = {}
    for row in rows:
        require(isinstance(row, dict) and all(text(row.get(key)) for key in
                ("id", "name", "group", "equipment")), "invalid catalog row")
        for field in ("primary", "secondary", "instructions", "aliases"):
            values = row.get(field, [] if field in ("instructions", "aliases") else None)
            require(isinstance(values, list) and all(map(text, values)), f"{row['id']}.{field}")
        result[row["id"]] = row
    if len(result) != len(rows):
        raise ValueError("duplicate catalog ID")
    return result


def mapping(rows):
    return digest(compact([[k, rows[k]["name"]] for k in sorted(rows)]))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def text(value):
    return isinstance(value, str) and bool(value.strip())


def check_tag(tag):
    require(re.fullmatch(r"[a-z]{2,3}(?:-[A-Z][a-z]{3})?(?:-[A-Z]{2})?", tag), "invalid tag")
    require(tag.split("-")[0] != "en", "English is provided by the catalog")


def search_key(label):
    return " ".join(unicodedata.normalize("NFKC", label).casefold().split())


def validate(pack, tag, rows):
    check_tag(tag)
    require(isinstance(pack, dict) and set(pack) == {"schema", "locale", "exercises", "terms"},
            "invalid fields")
    require(type(pack["schema"]) is int and pack["schema"] == 1 and pack["locale"] == tag,
            "unsupported schema or language mismatch")
    for field in ("exercises", "terms"):
        require(isinstance(pack[field], dict), field)
    require(pack["exercises"], "empty exercise translations")
    terms = set()
    for row in rows.values():
        terms.update(("group." + row["group"], "equipment." + row["equipment"]))
        terms.update("muscle." + t for t in row["primary"] + row["secondary"])
    for key, value in pack["terms"].items():
        require(key in terms and text(value), key)
    lookup = {}
    for key, entry in pack["exercises"].items():
        require(key in rows and isinstance(entry, dict) and text(entry.get("name")), key)
        require(not set(entry) - {"name", "aliases", "instructions", "sourceInstructionsSha256"}, key)
        for field in ("aliases", "instructions"):
            if field in entry:
                values = entry[field]
                require(isinstance(values, list) and values and all(map(text, values)), f"{key}.{field}")
        if "instructions" in entry or "sourceInstructionsSha256" in entry:
            steps = rows[key].get("instructions", [])
            require(steps and len(entry.get("instructions", [])) == len(steps)
                    and digest(compact(steps)) == entry.get("sourceInstructionsSha256"),
                    f"{key}: review all steps against source")
        for label in [entry["name"], *entry.get("aliases", [])]:
            lookup.setdefault(search_key(label), set()).add(key)
    # WHY: mobile export can carry extra aliases, including for untranslated rows.
    for key, row in rows.items():
        for label in [row["name"], *row.get("aliases", [])]:
            term = search_key(label)
            if term in lookup:
                lookup[term].add(key)
    return {label: sorted(ids) for label, ids in lookup.items() if len(ids) > 1}


def export(app, tag, check):
    check_tag(tag)
    pin = (app / "sdk/syntax-workout-sdk.rev").read_text().strip()
    require(re.fullmatch("[0-9a-f]{40}", pin), "invalid SDK pin")
    # WHY: translation-only changes may postdate the app's binary SDK pin.
    ref = f"{pin}:catalog/exercise-catalog.json"
    pinned = subprocess.run(["git", "show", ref], cwd=ROOT, capture_output=True)
    require(pinned.returncode == 0, f"SDK checkout must contain {pin}")
    source_path = ROOT / "exercise-catalog.json"
    require(source_path.read_bytes() == pinned.stdout, "SDK catalog differs from app pin")
    source = catalog(source_path)
    dest = app / "ios/Syntax/Catalog"
    mobile = dest / "exercise-catalog.json"
    target = catalog(mobile)
    require(mapping(source) == mapping(target), "mobile ID/name drift")
    for key, row in source.items():
        for field in ("instructions", "primary", "secondary", "equipment", "group"):
            require(row.get(field, []) == target[key].get(field, []),
                    f"mobile catalog drift: {key}.{field}")
    pack = load(ROOT / "locales" / f"{tag}.json")
    collisions = validate(pack, tag, source)
    for term, ids in validate(pack, tag, target).items():
        collisions[term] = sorted(set(collisions.get(term, [])) | set(ids))
    for term, ids in collisions.items():
        require(REVIEWED_AMBIGUITIES.get(tag, {}).get(term) == ids,
                f"review ambiguous label {term!r}: {ids}")
    data = compact(pack) + b"\n"
    meta = dict(schema=1, locale=tag, mappingSha256=mapping(source),
                catalogSha256=digest(mobile.read_bytes()), packSha256=digest(data),
                sdk=pin)
    prev = dest / f"exercise-l10n-{tag}.json"
    old = load(prev)["exercises"] if prev.exists() else {}
    new = pack["exercises"]
    print(f"{tag}: {len(new)}/{len(source)} names, "
          f"{sum('instructions' in e for e in new.values())}/"
          f"{sum(bool(e.get('instructions')) for e in source.values())} instructions")
    print(f"{len(pack['terms'])} terms, pack SHA-256 {meta['packSha256']}")
    print("Ambiguous:", collisions)
    print("Added:", sorted(new.keys() - old.keys()), "Removed:", sorted(old.keys() - new.keys()),
          "Changed:", sorted(k for k in old.keys() & new.keys() if old[k] != new[k]))
    for path, content in [(prev, data), (prev.with_suffix(".manifest.json"), compact(meta) + b"\n")]:
        if check:
            require(path.exists() and path.read_bytes() == content, f"out of date: {path}")
        else:
            path.write_bytes(content)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("--locale", default="zh-Hans")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    try:
        export(args.app, args.locale, args.check)
    except (OSError, ValueError) as error:
        parser.error(str(error))
