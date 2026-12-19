import { describe, expect, it } from 'vitest';
import { branches, elseArm, emptyElse } from './automation-branches';

const rule = (...types: string[]) =>
  types.map((action_type) => ({ action_type }));

describe('branches', () => {
  it('is nothing without a condition', () => {
    expect(branches(rule('set_stage', 'create_comment'))).toBeNull();
  });

  it('puts if, else if and else into one block', () => {
    const steps = rule(
      'create_comment',
      'condition',
      'condition',
      'set_stage',
      'else_branch',
      'condition',
      'set_stage',
      'else_branch',
      'create_comment',
    );
    const block = branches(steps);
    expect(block).toEqual({
      at: 1,
      arms: [
        { marker: -1, conditions: [1, 2], steps: [3] },
        { marker: 4, conditions: [5], steps: [6] },
        { marker: 7, conditions: [], steps: [8] },
      ],
    });
    expect(elseArm(block)?.marker).toBe(7);
  });

  it('has no else while there is no marker', () => {
    expect(elseArm(branches(rule('condition', 'set_stage')))).toBeUndefined();
  });

  it('knows a marker with nothing after it', () => {
    expect(emptyElse(rule('condition', 'set_stage', 'else_branch'))).toBe(true);
    expect(emptyElse(rule('condition', 'else_branch', 'set_stage'))).toBe(
      false,
    );
  });
});
