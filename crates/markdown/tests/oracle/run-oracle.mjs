// Run the vendored TypeScript parser/formatter. The files in ./src stay
// byte-identical to yuanjiadesu/syntax main. A temp copy only rewrites
// relative import specifiers from ".js" to ".ts" so Node can load them.
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const srcDir = process.argv[2] ?? join(here, "src");
const workoutsDir = process.argv[3];
if (!workoutsDir) {
  console.error("usage: node run-oracle.mjs <oracle-src> <workouts-dir>");
  process.exit(2);
}

const files = ["parser.ts", "format.ts", "validation.ts", "sanitize.ts", "types.ts"];

function rewriteSpecifiers(source, file) {
  const next = source.replace(/from "(\.\/[^"]+)\.js"/g, 'from "$1.ts"');
  const back = next.replace(/from "(\.\/[^"]+)\.ts"/g, 'from "$1.js"');
  if (back !== source) {
    throw new Error(`${file}: specifier rewrite is not reversible`);
  }
  return next;
}

const temp = mkdtempSync(join(tmpdir(), "syntax-oracle-"));
try {
  for (const file of files) {
    const original = readFileSync(join(srcDir, file), "utf8");
    writeFileSync(join(temp, file), rewriteSpecifiers(original, file));
  }
  writeFileSync(
    join(temp, "drive.ts"),
    [
      'import { readFileSync } from "node:fs";',
      'import { parseAndValidate } from "./parser.ts";',
      'import { formatWorkout } from "./format.ts";',
      "const content = readFileSync(process.argv[2], \"utf8\");",
      "const { log, validation } = parseAndValidate(content);",
      "const formatted = formatWorkout(structuredClone(log));",
      "process.stdout.write(",
      "  JSON.stringify({",
      "    parsed: log,",
      "    validation,",
      "    formatted,",
      "    formatEqualsInput: formatted === content,",
      "  }),",
      ");",
      "",
    ].join("\n"),
  );

  const names = readdirSync(workoutsDir)
    .filter((name) => name.endsWith(".workout.md"))
    .sort();
  const results = [];
  for (const name of names) {
    const path = join(workoutsDir, name);
    const run = spawnSync(
      process.execPath,
      ["--experimental-strip-types", join(temp, "drive.ts"), path],
      { encoding: "utf8" },
    );
    if (run.status !== 0) {
      console.error(run.stderr || run.stdout);
      throw new Error(`oracle failed on ${name} (exit ${run.status})`);
    }
    results.push({ file: name, ...JSON.parse(run.stdout) });
  }
  process.stdout.write(JSON.stringify(results));
} finally {
  rmSync(temp, { recursive: true, force: true });
}
