import { describe, expect, it } from 'vitest';
import { branches, emptyElse } from './automation-branches';

const rule = (...types: string[]) =>
  types.map((action_type) => ({ action_type }));

describe('branches', () => {
  it('is nothing without a condition', () => {
    expect(branches(rule('set_stage', 'create_comment'))).toBeNull();
  });

  it('puts conditions, then and else into one block', () => {
    const steps = rule(
      'create_comment',
      'condition',
      'condition',
      'set_stage',
      'else_branch',
      'create_comment',
    );
    expect(branches(steps)).toEqual({
      at: 1,
      conditions: [1, 2],
      yes: [3],
      elseAt: 4,
      otherwise: [5],
    });
  });

  it('has an open else while there is no marker', () => {
    expect(branches(rule('condition', 'set_stage'))).toMatchObject({
      yes: [1],
      elseAt: -1,
      otherwise: [],
    });
  });

  it('knows a marker with nothing after it', () => {
    expect(emptyElse(rule('condition', 'set_stage', 'else_branch'))).toBe(true);
    expect(emptyElse(rule('condition', 'else_branch', 'set_stage'))).toBe(
      false,
    );
  });
});
