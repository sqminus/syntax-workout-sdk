import { readFileSync } from 'fs';
import { computeTreeStats } from '../index.js';
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

describe('computeTreeStats', () => {
  it('computes stats for straight-sets workout', () => {
    const json = readFileSync('../../examples/strength/straight-sets.json', 'utf-8');
    const result = JSON.parse(computeTreeStats(json));

    assert.equal(result.total_sets, 3);
    assert.equal(result.total_reps, 14);
    assert.ok(Math.abs(result.total_volume_kg - 1120.0) < 0.01);

    assert.equal(result.exercises.length, 1);
    assert.equal(result.exercises[0].name, 'Bench Press');
    assert.equal(result.exercises[0].sets, 3);
    assert.ok(result.exercises[0].estimated_1rm > 93);
  });

  it('computes stats for supersets workout', () => {
    const json = readFileSync('../../examples/strength/supersets.json', 'utf-8');
    const result = JSON.parse(computeTreeStats(json));

    assert.equal(result.total_sets, 4);
    assert.equal(result.exercises.length, 2);
    assert.equal(result.exercises[0].name, 'DB Row');
    assert.equal(result.exercises[1].name, 'Incline Press');
  });

  it('returns zero volume for endurance workout', () => {
    const json = readFileSync('../../examples/endurance/easy-run.json', 'utf-8');
    const result = JSON.parse(computeTreeStats(json));

    assert.equal(result.total_sets, 1);
    assert.equal(result.total_reps, 0);
    assert.ok(Math.abs(result.total_volume_kg) < 0.01);
  });
});
