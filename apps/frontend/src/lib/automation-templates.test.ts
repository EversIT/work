import { describe, expect, it } from 'vitest';
import { resolveDraft } from './automation-text';
import { TEMPLATES } from './automation-templates';

const lk = {
  fields: [
    {
      slug: 'priority',
      name: 'Priority',
      type: 'dropdown',
      multiple: false,
      items: [{ item: 'High' }, { item: 'Low' }],
    },
    { slug: 'due_at', name: 'Due date', type: 'date' },
  ],
  stages: [
    { id: 's1', name: 'To do' },
    { id: 's2', name: 'In progress' },
    { id: 's3', name: 'Done' },
  ],
  members: [{ user_id: 'u1', first_name: 'Anna', last_name: 'Meyer' }],
} as unknown as Parameters<typeof resolveDraft>[1];

describe('rule templates', () => {
  it.each(TEMPLATES.map((t) => [t.id, t] as const))(
    '%s turns into a rule for a project that has the names it uses',
    (_id, tpl) => {
      const r = resolveDraft(tpl.draft, lk);
      expect(r).not.toBeNull();
      expect(r?.unknown).toEqual([]);
      expect(r?.rule.steps.length).toBeGreaterThan(0);
    },
  );

  it('puts the status id into a scheduled rule', () => {
    const weekly = TEMPLATES.find((t) => t.id === 'weekly')!;
    const r = resolveDraft(weekly.draft, lk);
    expect(r?.rule.trigger_type).toBe('scheduled');
    expect(r?.rule.trigger_config).toMatchObject({
      every: 'week',
      weekday: 0,
      at: '09:00',
      stage_id: 's2',
    });
  });

  it('keeps the otherwise-branch of the priority template in place', () => {
    const p = TEMPLATES.find((t) => t.id === 'priority')!;
    const types = resolveDraft(p.draft, lk)?.rule.steps.map(
      (s) => s.action_type,
    );
    expect(types).toEqual([
      'condition',
      'create_comment',
      'else_branch',
      'create_comment',
    ]);
  });
});
