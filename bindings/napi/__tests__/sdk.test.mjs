import { readFileSync } from 'fs';
import { parseWorkout, validateWorkout, countSets } from '../index.js';
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

describe('syntax-workout-sdk', () => {
  it('parses straight-sets example', () => {
    const json = readFileSync('../../examples/strength/straight-sets.json', 'utf-8');
    const result = parseWorkout(json);
    const parsed = JSON.parse(result);
    assert.equal(parsed.sport, 'strength');
    assert.equal(parsed.root.name, 'Push Day A');
  });

  it('validates supersets example', () => {
    const json = readFileSync('../../examples/strength/supersets.json', 'utf-8');
    const errors = validateWorkout(json);
    assert.equal(errors.length, 0);
  });

  it('counts sets in straight-sets example', () => {
    const json = readFileSync('../../examples/strength/straight-sets.json', 'utf-8');
    const count = countSets(json);
    assert.equal(count, 3);
  });

  it('rejects invalid JSON', () => {
    assert.throws(() => parseWorkout('not json'), /parse error/);
  });
});
