// swift-tools-version: 6.0
import PackageDescription

// WHY: the generated clang module map links Darwin, so this Linux harness
// builds a separate module from the same generated header.
let package = Package(
    name: "syntax-workout-uniffi",
    targets: [
        .target(
            name: "syntax_workout_uniffiFFI",
            path: "ffi",
            sources: ["src/anchor.c"],
            publicHeadersPath: "include",
            linkerSettings: [
                .linkedLibrary("syntax_workout_uniffi"),
            ]
        ),
        .target(
            name: "SyntaxWorkoutUniffi",
            dependencies: ["syntax_workout_uniffiFFI"],
            path: "generated",
            exclude: [
                "syntax_workout_uniffiFFI.h",
                "syntax_workout_uniffiFFI.modulemap",
            ],
            sources: ["syntax_workout_uniffi.swift"]
        ),
        .executableTarget(
            name: "boundary-compare",
            dependencies: ["SyntaxWorkoutUniffi"],
            path: "Sources/BoundaryCompare"
        ),
    ]
)
