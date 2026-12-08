# Security policy

## Supported versions

Security fixes go into the latest release of each published package:
`syntax-workout-core` (crates.io), `@syntax-workout/sdk` (npm), and
`syntax-workout-sdk` (PyPI). Older versions are not patched.

| Version | Supported |
|---------|-----------|
| 0.3.x   | Yes       |
| < 0.3   | No        |

## Reporting a vulnerability

Please do not open a public issue for a vulnerability.

Report it privately through GitHub: on the repository page, open
**Security → Report a vulnerability**. Include the affected package and
version, a minimal input that reproduces the problem (for example a workout
JSON, `.workout.md`, or CSV file), and the impact you observed.

We aim to acknowledge reports within 7 days, confirm the issue,
agree on a disclosure date with you, and credit you in the release notes
unless you prefer otherwise.

## Scope

In scope: memory-safety or panic issues reachable from untrusted input in the
Rust crates or the Node.js, Python, Swift, and Kotlin bindings; path handling
in `syntax-import` and the `syntax` CLI that could write outside the target
vault; and anything that lets crafted input corrupt existing vault files.
