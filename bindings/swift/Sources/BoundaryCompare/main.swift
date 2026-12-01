import Foundation
import SyntaxWorkoutUniffi

// Canonical JSONL. Key order matches bindings/swift/src/report.rs.
// Floats are 16 lowercase hex digits of the IEEE-754 bit pattern.

func die(_ message: String, code: Int32 = 1) -> Never {
    let data = Data((message + "\n").utf8)
    FileHandle.standardError.write(data)
    exit(code)
}

let arguments = CommandLine.arguments
guard arguments.count == 2 else {
    die("usage: boundary-compare <repo-root>", code: 2)
}

let repoRoot = URL(fileURLWithPath: arguments[1], isDirectory: true)
let casesURL = repoRoot.appendingPathComponent("bindings/swift/fixtures/cases.json")
let casesData = try Data(contentsOf: casesURL)
let cases = try JSONSerialization.jsonObject(with: casesData) as! [[String: Any]]

for item in cases {
    let name = item["name"] as! String
    let op = item["op"] as! String
    do {
        let line = try render(repoRoot: repoRoot, name: name, op: op, item: item)
        print(line)
    } catch let error as BoundaryError {
        print(errorLine(name: name, error: error))
    } catch {
        die("\(name): error crossed the boundary: \(error)")
    }
}

func render(repoRoot: URL, name: String, op: String, item: [String: Any]) throws -> String {
    if op == "probe_panic" {
        try probePanicIsInternal()
        die("\(name): probe returned success")
    }
    if op == "write_routine" {
        let routine = try writeRoutine(title: item["title"] as! String, names: item["names"] as! [String])
        return try valueLine(name: name, key: "routine", value: ["slug": routine.slug, "markdown": routine.markdown])
    }
    let markdown = try caseMarkdown(repoRoot: repoRoot, item: item)
    switch op {
    case "read_plan":
        let plan = readPlan(markdown: markdown)
        return try valueLine(name: name, key: "plan", value: [
            "title": plan.title as Any? ?? NSNull(),
            "note": plan.note as Any? ?? NSNull(),
            "scheduled": plan.scheduled as Any? ?? NSNull(),
            "exercises": plan.exercises.map { ["name": $0.name, "target": $0.target as Any? ?? NSNull()] },
        ])
    case "parse":
        let view = try parseDocument(markdown: markdown)
        return successLine(name: name, view: view, candidate: nil)
    case "add_set":
        let applied = try applyCommand(
            markdown: markdown,
            command: .addSet(exerciseIndex: requiredU32(item, "exercise_index"), draft: setSpec(item["set"]))
        )
        return successLine(name: name, view: applied.view, candidate: applied.candidateMarkdown)
    case "start_workout":
        let applied = try applyCommand(
            markdown: markdown,
            command: .startWorkout(title: optionalString(item["title"]), date: optionalString(item["date"]))
        )
        return successLine(name: name, view: applied.view, candidate: applied.candidateMarkdown)
    case "edit_set":
        let applied = try applyCommand(
            markdown: markdown,
            command: .editSet(
                exerciseIndex: requiredU32(item, "exercise_index"),
                setIndex: requiredU32(item, "set_index"),
                draft: setSpec(item["set"])
            )
        )
        return successLine(name: name, view: applied.view, candidate: applied.candidateMarkdown)
    case "delete_set":
        let applied = try applyCommand(
            markdown: markdown,
            command: .deleteSet(
                exerciseIndex: requiredU32(item, "exercise_index"),
                setIndex: requiredU32(item, "set_index")
            )
        )
        return successLine(name: name, view: applied.view, candidate: applied.candidateMarkdown)
    case "finish_workout":
        let applied = try applyCommand(markdown: markdown, command: .finishWorkout)
        return successLine(name: name, view: applied.view, candidate: applied.candidateMarkdown)
    default:
        let applied = try editHeading(markdown: markdown, edit: headingEdit(op: op, item: item))
        return successLine(name: name, view: applied.view, candidate: applied.candidateMarkdown)
    }
}

func headingEdit(op: String, item: [String: Any]) -> HeadingEdit {
    switch op {
    case "append_exercises":
        return .appendExercises(names: item["names"] as! [String])
    case "rename_exercise":
        return .renameExercise(exerciseIndex: requiredU32(item, "exercise_index"), name: item["exercise_name"] as! String)
    case "remove_empty_exercise":
        return .removeEmptyExercise(exerciseIndex: requiredU32(item, "exercise_index"))
    case "rename_workout":
        return .renameWorkout(title: item["title"] as! String)
    case "set_duration":
        return .setDuration(seconds: requiredU32(item, "seconds"))
    default:
        die("unknown op \(op)")
    }
}

func valueLine(name: String, key: String, value: [String: Any]) throws -> String {
    let data = try JSONSerialization.data(
        withJSONObject: ["case": name, "status": "ok", key: value],
        options: [.sortedKeys]
    )
    // Match serde_json's slash encoding on the package's macOS deployment target.
    return String(decoding: data, as: UTF8.self).replacingOccurrences(of: "\\/", with: "/")
}

func caseMarkdown(repoRoot: URL, item: [String: Any]) throws -> String {
    if let inline = item["markdown"] as? String {
        return inline
    }
    guard let relative = item["markdown_file"] as? String else {
        die("case needs markdown or markdown_file")
    }
    let url = URL(fileURLWithPath: relative, relativeTo: repoRoot)
    return try String(contentsOf: url, encoding: .utf8)
}

func setSpec(_ value: Any?) -> SetSpec {
    let object = value as! [String: Any]
    let unit: MassUnitSpec?
    switch object["unit"] as? String {
    case nil:
        unit = nil
    case "kg":
        unit = .kg
    case "lbs":
        unit = .lbs
    default:
        die("unknown unit")
    }
    return SetSpec(
        weight: optionalDouble(object["weight"]),
        unit: unit,
        bodyweight: object["bodyweight"] as? Bool ?? false,
        reps: optionalU32(object["reps"]),
        rpe: optionalDouble(object["rpe"]),
        warmup: object["warmup"] as? Bool ?? false,
        note: optionalString(object["note"]),
        duration: optionalString(object["duration"]),
        distance: optionalString(object["distance"])
    )
}

func requiredU32(_ item: [String: Any], _ key: String) -> UInt32 {
    guard let number = item[key] as? NSNumber, let value = UInt32(exactly: number.int64Value) else {
        die("\(key) must be a u32")
    }
    return value
}

func optionalString(_ value: Any?) -> String? {
    if value == nil || value is NSNull {
        return nil
    }
    return value as? String
}

func optionalDouble(_ value: Any?) -> Double? {
    if value == nil || value is NSNull {
        return nil
    }
    return (value as? NSNumber)?.doubleValue
}

func optionalU32(_ value: Any?) -> UInt32? {
    if value == nil || value is NSNull {
        return nil
    }
    guard let number = value as? NSNumber else {
        return nil
    }
    return UInt32(exactly: number.int64Value)
}

func successLine(name: String, view: DocumentView, candidate: String?) -> String {
    var out = "{"
    key(&out, "case")
    string(&out, name)
    key(&out, "status")
    string(&out, "ok")
    key(&out, "editability")
    switch view.editability {
    case .editable:
        string(&out, "editable")
    case .readOnly:
        string(&out, "read_only")
    }
    key(&out, "formatted")
    string(&out, view.formatted)
    key(&out, "diagnostics")
    diagnostics(&out, view.diagnostics)
    key(&out, "heading")
    if let heading = view.heading {
        out += "{"
        key(&out, "date")
        optionalString(&out, heading.date)
        key(&out, "title")
        string(&out, heading.title)
        out += "}"
    } else {
        out += "null"
    }
    key(&out, "metadata")
    out += "["
    for (index, entry) in view.metadata.enumerated() {
        if index > 0 { out += "," }
        out += "{"
        key(&out, "key")
        string(&out, entry.key)
        key(&out, "value")
        string(&out, entry.value)
        out += "}"
    }
    out += "]"
    key(&out, "exercises")
    exercises(&out, view.exercises)
    key(&out, "candidate_markdown")
    optionalString(&out, candidate)
    out += "}"
    return out
}

func errorLine(name: String, error: BoundaryError) -> String {
    let kind: String
    let code: String?
    let message: String
    let records: [DiagnosticRecord]
    switch error {
    case let .UnsupportedSyntax(diagnostics):
        kind = "unsupported_syntax"
        code = nil
        message = ""
        records = diagnostics
    case let .Validation(validationCode, validationMessage):
        kind = "validation"
        code = validationCode
        message = validationMessage
        records = []
    case let .InternalFailure(failure):
        kind = "internal_failure"
        code = nil
        message = failure
        records = []
    }
    var out = "{"
    key(&out, "case")
    string(&out, name)
    key(&out, "status")
    string(&out, "error")
    key(&out, "kind")
    string(&out, kind)
    key(&out, "code")
    optionalString(&out, code)
    key(&out, "message")
    string(&out, message)
    key(&out, "diagnostics")
    diagnostics(&out, records)
    out += "}"
    return out
}

func diagnostics(_ out: inout String, _ records: [DiagnosticRecord]) {
    out += "["
    for (index, diagnostic) in records.enumerated() {
        if index > 0 { out += "," }
        out += "{"
        key(&out, "line")
        out += String(diagnostic.line)
        key(&out, "construct")
        string(&out, diagnostic.construct)
        key(&out, "message")
        string(&out, diagnostic.message)
        out += "}"
    }
    out += "]"
}

func exercises(_ out: inout String, _ records: [ExerciseRecord]) {
    out += "["
    for (index, exercise) in records.enumerated() {
        if index > 0 { out += "," }
        out += "{"
        key(&out, "index")
        out += String(exercise.index)
        key(&out, "level")
        out += String(exercise.level)
        key(&out, "raw_heading")
        string(&out, exercise.rawHeading)
        key(&out, "name")
        string(&out, exercise.name)
        key(&out, "sets")
        sets(&out, exercise.sets)
        out += "}"
    }
    out += "]"
}

func sets(_ out: inout String, _ records: [SetRecord]) {
    out += "["
    for (index, set) in records.enumerated() {
        if index > 0 { out += "," }
        out += "{"
        key(&out, "index")
        out += String(set.index)
        key(&out, "raw")
        string(&out, set.raw)
        key(&out, "warmup")
        out += set.warmup ? "true" : "false"
        key(&out, "note")
        optionalString(&out, set.note)
        key(&out, "rpe")
        optionalBits(&out, set.rpe)
        key(&out, "body")
        body(&out, set.body)
        out += "}"
    }
    out += "]"
}

func body(_ out: inout String, _ value: SetBodyView) {
    out += "{"
    switch value {
    case let .load(weight, unit, unitExplicit, reps):
        key(&out, "kind")
        string(&out, "load")
        key(&out, "weight")
        optionalBits(&out, weight)
        key(&out, "unit")
        switch unit {
        case .kg: string(&out, "kg")
        case .lbs: string(&out, "lbs")
        case .bodyweight: string(&out, "bodyweight")
        }
        key(&out, "unit_explicit")
        out += unitExplicit ? "true" : "false"
        key(&out, "reps")
        out += String(reps)
    case let .timed(duration):
        key(&out, "kind")
        string(&out, "timed")
        key(&out, "duration")
        string(&out, duration)
    case let .distance(distance):
        key(&out, "kind")
        string(&out, "distance")
        key(&out, "distance")
        string(&out, distance)
    case let .cardio(distance, duration, load):
        key(&out, "kind")
        string(&out, "cardio")
        key(&out, "distance")
        string(&out, distance)
        key(&out, "duration")
        string(&out, duration)
        key(&out, "load")
        if let load {
            out += "{"
            key(&out, "weight")
            string(&out, f64Bits(load.weight))
            key(&out, "unit")
            switch load.unit {
            case .kg: string(&out, "kg")
            case .lbs: string(&out, "lbs")
            }
            out += "}"
        } else {
            out += "null"
        }
    case let .labeled(label, value):
        key(&out, "kind")
        string(&out, "labeled")
        key(&out, "label")
        switch label {
        case .distance: string(&out, "distance")
        case .pace: string(&out, "pace")
        case .target: string(&out, "target")
        case .time: string(&out, "time")
        case .duration: string(&out, "duration")
        }
        key(&out, "value")
        string(&out, value)
    }
    out += "}"
}

func key(_ out: inout String, _ name: String) {
    if !out.hasSuffix("{") {
        out += ","
    }
    out += "\"\(name)\":"
}

func string(_ out: inout String, _ value: String) {
    out += jsonString(value)
}

func optionalString(_ out: inout String, _ value: String?) {
    if let value {
        string(&out, value)
    } else {
        out += "null"
    }
}

func optionalBits(_ out: inout String, _ value: Double?) {
    if let value {
        string(&out, f64Bits(value))
    } else {
        out += "null"
    }
}

func f64Bits(_ value: Double) -> String {
    String(format: "%016llx", value.bitPattern)
}

func jsonString(_ value: String) -> String {
    var out = "\""
    for scalar in value.unicodeScalars {
        switch scalar.value {
        case 0x22:
            out += "\\\""
        case 0x5C:
            out += "\\\\"
        case 0x08:
            out += "\\b"
        case 0x0C:
            out += "\\f"
        case 0x0A:
            out += "\\n"
        case 0x0D:
            out += "\\r"
        case 0x09:
            out += "\\t"
        case 0..<0x20:
            out += String(format: "\\u%04x", scalar.value)
        default:
            out.unicodeScalars.append(scalar)
        }
    }
    out += "\""
    return out
}
