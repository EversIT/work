import { describe, expect, it } from 'vitest';
import { checkRule } from './automation-check';

const rule = (
  steps: { action_type: string; config: Record<string, unknown> }[],
) => ({
  name: 'R',
  trigger_type: 'card_created',
  trigger_config: {},
  steps,
});

describe('checkRule', () => {
  it('accepts a finished rule', () => {
    expect(
      checkRule(
        rule([{ action_type: 'create_comment', config: { content: 'Hi' } }]),
      ),
    ).toEqual([]);
  });

  it('asks for a name and an action first', () => {
    expect(checkRule({ ...rule([]), name: ' ' })).toEqual([
      { at: 'rule', key: 'name' },
      { at: 'rule', key: 'noSteps' },
    ]);
  });

  it('points at the step that lacks something', () => {
    const p = checkRule(
      rule([
        { action_type: 'create_comment', config: { content: 'x' } },
        { action_type: 'set_stage', config: {} },
        { action_type: 'send_email', config: { to: 'u1' } },
      ]),
    );
    expect(p).toEqual([
      { at: 1, key: 'stage' },
      { at: 2, key: 'subject' },
    ]);
  });

  it('wants a condition before an otherwise, and an action after a condition', () => {
    expect(
      checkRule(rule([{ action_type: 'else_branch', config: {} }])).map(
        (x) => x.key,
      ),
    ).toEqual(['elseNeedsCondition', 'endsOnCondition']);
    expect(
      checkRule(
        rule([
          {
            action_type: 'condition',
            config: { field: 'stage', operator: 'is_empty' },
          },
        ]),
      ),
    ).toEqual([{ at: 0, key: 'endsOnCondition' }]);
  });

  it('checks the key of a linked issue', () => {
    expect(
      checkRule(
        rule([{ action_type: 'link_issues', config: { issue_key: 'nope' } }]),
      ),
    ).toEqual([{ at: 0, key: 'issueKey' }]);
  });
});
