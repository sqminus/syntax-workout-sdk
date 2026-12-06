import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, resolve } from 'node:path';
import { describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const napiDir = resolve(__dirname, '..');
const require = createRequire(import.meta.url);

function snakeToCamel(name) {
  return name.replace(/_([a-z0-9])/g, (_, ch) => ch.toUpperCase());
}

function parseRustExports(source) {
  const exports = [];
  const pattern = /#\[napi(?:\(([^)]*)\))?\]\s*(?:pub\s+)?(?:async\s+)?fn\s+([a-zA-Z0-9_]+)/g;
  for (const match of source.matchAll(pattern)) {
    const attrs = match[1] ?? '';
    const jsNameMatch = attrs.match(/js_name\s*=\s*"([^"]+)"/);
    exports.push(jsNameMatch ? jsNameMatch[1] : snakeToCamel(match[2]));
  }
  return exports.sort();
}

function parseDtsExports(source) {
  const exports = [];
  for (const match of source.matchAll(/^export\s+declare\s+function\s+([a-zA-Z0-9_]+)\s*\(/gm)) {
    exports.push(match[1]);
  }
  return exports.sort();
}

function parseMajor(versionRange) {
  const match = versionRange.match(/(\d+)/);
  return match ? Number(match[1]) : null;
}

describe('napi binding surface parity', () => {
  const rustSource = readFileSync(resolve(napiDir, 'src/lib.rs'), 'utf8');
  const expectedExports = parseRustExports(rustSource);

  it('index.js exports match #[napi] functions in src/lib.rs', () => {
    assert.ok(expectedExports.length > 0, 'Expected at least one #[napi] export in src/lib.rs');
    const mod = require(resolve(napiDir, 'index.js'));
    const jsExports = Object.keys(mod)
      .filter((key) => typeof mod[key] === 'function')
      .sort();

    assert.deepEqual(
      jsExports,
      expectedExports,
      'bindings/napi/index.js exports drifted from bindings/napi/src/lib.rs. Run `cd bindings/napi && npm run build` and commit the regenerated files.',
    );
  });

  it('index.d.ts declarations match #[napi] functions in src/lib.rs', () => {
    const dtsSource = readFileSync(resolve(napiDir, 'index.d.ts'), 'utf8');
    assert.ok(
      dtsSource.trim().length > 0,
      'bindings/napi/index.d.ts is empty. Ensure @napi-rs/cli major version matches napi-derive and run `cd bindings/napi && npm run build`.',
    );
    const dtsExports = parseDtsExports(dtsSource);

    assert.deepEqual(
      dtsExports,
      expectedExports,
      'bindings/napi/index.d.ts declarations drifted from bindings/napi/src/lib.rs. Run `cd bindings/napi && npm run build` and commit the regenerated files.',
    );
  });

  it('@napi-rs/cli major version matches napi-derive in Cargo.toml', () => {
    const pkg = JSON.parse(readFileSync(resolve(napiDir, 'package.json'), 'utf8'));
    const cargoToml = readFileSync(resolve(napiDir, 'Cargo.toml'), 'utf8');
    const cliRange = pkg.devDependencies?.['@napi-rs/cli'] ?? '';
    const deriveMatch = cargoToml.match(/^napi-derive\s*=\s*(?:"([^"]+)"|\{[^}]*version\s*=\s*"([^"]+)")/m);
    const deriveRange = deriveMatch ? (deriveMatch[1] ?? deriveMatch[2]) : '';

    const cliMajor = parseMajor(cliRange);
    const deriveMajor = parseMajor(deriveRange);
    assert.ok(cliMajor !== null && deriveMajor !== null, 'Could not parse @napi-rs/cli or napi-derive version');
    assert.equal(
      cliMajor,
      deriveMajor,
      `@napi-rs/cli (^${cliMajor}) and napi-derive (${deriveMajor}) major versions must match or napi build will emit an empty index.d.ts. Align them in bindings/napi/package.json and bindings/napi/Cargo.toml.`,
    );
  });
});
