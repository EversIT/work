/** What is still missing in a rule, and where, so the builder can guide a person to it. */
export type Problem = {
  /** The rule itself, its trigger, or the index of a step. */
  at: 'rule' | 'trigger' | number;
  /** A key under `automations.problem`. */
  key: string;
};

type CheckDraft = {
  name: string;
  trigger_type: string;
  trigger_config: Record<string, unknown>;
  steps: { action_type: string; config: Record<string, unknown> }[];
};

const text = (v: unknown) => typeof v === 'string' && v.trim() !== '';

function stepProblem(
  s: CheckDraft['steps'][number],
  before: CheckDraft['steps'],
): string | null {
  const c = s.config;
  switch (s.action_type) {
    case 'set_field':
      return !text(c.field)
        ? 'field'
        : c.value === undefined || c.value === '' || c.value === null
          ? 'value'
          : null;
    case 'set_stage':
      return text(c.stage_id) ? null : 'stage';
    case 'change_assignee': {
      const any = (k: unknown) => Array.isArray(k) && k.length > 0;
      return any(c.add) || any(c.remove) || c.clear ? null : 'person';
    }
    case 'create_comment':
      return text(c.content) ? null : 'comment';
    case 'create_card':
    case 'create_sub_card':
      return text((c.data as Record<string, unknown> | undefined)?.title)
        ? null
        : 'title';
    case 'send_webhook':
      return text(c.url) ? null : 'url';
    case 'send_email':
      return !text(c.to) ? 'recipient' : !text(c.subject) ? 'subject' : null;
    case 'condition':
      if (!text(c.field)) return 'field';
      if (['is_empty', 'is_not_empty'].includes(String(c.operator)))
        return null;
      return c.value === undefined || c.value === '' || c.value === null
        ? 'compare'
        : null;
    case 'else_branch':
      if (!before.some((x) => x.action_type === 'condition'))
        return 'elseNeedsCondition';
      // Only an "else if" may be followed by another branch.
      return before.some(
        (x, i) =>
          x.action_type === 'else_branch' &&
          before[i + 1]?.action_type !== 'condition',
      )
        ? 'oneElse'
        : null;
    case 'link_issues':
      return /^[A-Za-z0-9]+-\d+$/.test(String(c.issue_key ?? '').trim())
        ? null
        : 'issueKey';
    case 'log_work': {
      const m = Number(c.minutes);
      return m >= 1 && m <= 10080 ? null : 'hours';
    }
    case 'manage_watchers': {
      const any = (k: unknown) => Array.isArray(k) && k.length > 0;
      return any(c.add) || any(c.remove) ? null : 'person';
    }
    case 'delete_issue':
      return null;
    case 'log_action':
      return text(c.message) ? null : 'message';
    default:
      return null;
  }
}

/** The problems of a rule, in the order a person should fix them. */
export function checkRule(d: CheckDraft): Problem[] {
  const out: Problem[] = [];
  if (!d.name.trim()) out.push({ at: 'rule', key: 'name' });
  const c = d.trigger_config;
  if (
    d.trigger_type === 'scheduled' &&
    !/^\d{1,2}:\d{2}$/.test(String(c.at ?? '08:00'))
  )
    out.push({ at: 'trigger', key: 'time' });
  if (d.steps.length === 0) out.push({ at: 'rule', key: 'noSteps' });
  d.steps.forEach((s, i) => {
    const key = stepProblem(s, d.steps.slice(0, i));
    if (key) out.push({ at: i, key });
  });
  const last = d.steps[d.steps.length - 1];
  if (last && ['condition', 'else_branch'].includes(last.action_type))
    out.push({ at: d.steps.length - 1, key: 'endsOnCondition' });
  return out;
}
