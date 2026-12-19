import type { FieldOut } from '../api/generated/model';

/** A rule in the shape the builder edits. */
export type RuleLike = {
  trigger_type: string;
  trigger_config: Record<string, unknown>;
  steps: { action_type: string; config: Record<string, unknown> }[];
};

export type RuleLookups = {
  fields: FieldOut[];
  stages: { id: string; name: string }[];
  types?: { id: string; name: string }[];
  members: { user_id: string; first_name: string; last_name: string }[];
};

/** A translator: `useTranslations('automations')`, or anything with the same call shape. */
export type T = (
  key: string,
  values?: Record<string, string | number>,
) => string;

const person = (lk: RuleLookups, id: unknown) => {
  const m = lk.members.find((x) => x.user_id === id);
  return m ? `${m.first_name} ${m.last_name}` : '';
};
const stageName = (lk: RuleLookups, ids: unknown) => {
  const id = Array.isArray(ids) ? ids[0] : ids;
  return lk.stages.find((s) => s.id === id)?.name ?? '';
};
const fieldName = (lk: RuleLookups, slug: unknown) =>
  lk.fields.find((f) => f.slug === slug)?.name ?? String(slug ?? '');
const show = (v: unknown): string =>
  v === null || v === undefined || v === ''
    ? ''
    : Array.isArray(v)
      ? v.map(show).join(', ')
      : String(v);

function when(rule: RuleLike, lk: RuleLookups, t: T): string {
  const c = rule.trigger_config;
  switch (rule.trigger_type) {
    case 'card_created':
      return t('explain.card_created');
    case 'comment_created':
    case 'comment_updated':
    case 'comment_deleted':
    case 'card_deleted':
    case 'attachment_added':
    case 'attachment_removed':
      return t(`explain.${rule.trigger_type}`);
    case 'webhook':
      return t('explain.webhook');
    case 'manual':
      return t('explain.manual');
    case 'scheduled': {
      const every = ['hour', 'day', 'week', 'month'].includes(String(c.every))
        ? String(c.every)
        : 'day';
      return t(`explain.scheduled_${every}`, { at: show(c.at) || '08:00' });
    }
    case 'field_updated': {
      const field = fieldName(lk, c.field);
      if (!field) return t('explain.field_any');
      if (c.from && c.to)
        return t('explain.field_from_to', {
          field,
          from: show(c.from),
          to: show(c.to),
        });
      if (c.to) return t('explain.field_to', { field, to: show(c.to) });
      return t('explain.field_changes', { field });
    }
    case 'stage_changed': {
      const from = stageName(lk, c.from);
      const to = stageName(lk, c.to);
      if (from && to) return t('explain.stage_from_to', { from, to });
      if (to) return t('explain.stage_to', { to });
      if (from) return t('explain.stage_from', { from });
      return t('explain.stage_any');
    }
    case 'assignee_added':
    case 'assignee_removed': {
      const user = person(lk, c.user_id);
      const key = `explain.${rule.trigger_type}${user ? '_user' : ''}`;
      return t(key, { user });
    }
    case 'date_arrives': {
      const field = fieldName(lk, c.field ?? 'due_at');
      const minutes =
        typeof c.offset_minutes === 'number' ? c.offset_minutes : 0;
      if (minutes === 0) return t('explain.date_on', { field });
      const hours = Math.abs(minutes / 60);
      return t(minutes < 0 ? 'explain.date_before' : 'explain.date_after', {
        hours,
        field,
      });
    }
    default:
      return t('explain.unknown_trigger');
  }
}

function host(url: unknown): string {
  try {
    return new URL(String(url)).host;
  } catch {
    return '';
  }
}

function then(step: RuleLike['steps'][number], lk: RuleLookups, t: T): string {
  const c = step.config;
  // A person, or what stands for one until the rule runs ("the reporter").
  const who = (id: unknown) =>
    typeof id === 'string' && id.startsWith('$')
      ? t(`people.${id.slice(1)}`)
      : person(lk, id);
  switch (step.action_type) {
    case 'set_field':
      return t('explain.set_field', {
        field: fieldName(lk, c.field),
        value: show(c.value) || '–',
      });
    case 'set_stage':
      return t('explain.set_stage', {
        stage: stageName(lk, c.stage_id) || '?',
      });
    case 'change_assignee': {
      const add = Array.isArray(c.add) ? who(c.add[0]) : '';
      const remove = Array.isArray(c.remove) ? who(c.remove[0]) : '';
      if (add && remove) return t('explain.swap_assignee', { add, remove });
      if (add) return t('explain.add_assignee', { user: add });
      if (c.clear) return t('explain.unassign');
      if (remove) return t('explain.remove_assignee', { user: remove });
      return t('explain.change_assignee');
    }
    case 'create_comment': {
      const text = show(c.content).replace(/\s+/g, ' ');
      return t('explain.create_comment', {
        text: text.length > 60 ? `${text.slice(0, 57)}…` : text,
      });
    }
    case 'condition': {
      const field =
        c.field === 'stage'
          ? t('explain.stageWord')
          : c.field === '$type'
            ? t('issueType')
            : c.field === '$initiator'
              ? t('people.initiator')
              : fieldName(lk, c.field);
      const op = String(c.operator ?? 'equals');
      const name = (v: unknown) =>
        c.field === 'stage'
          ? stageName(lk, v)
          : lk.types?.find((x) => x.id === v)?.name || who(v) || show(v);
      const value = (Array.isArray(c.value) ? c.value : [c.value])
        .map(name)
        .join(', ');
      return t('explain.condition', {
        field: field || '?',
        operator: t(`operators.${op}`),
        value,
      });
    }
    case 'log_action':
      return t('explain.log_action');
    case 'delete_issue':
      return t('explain.delete_issue');
    case 'manage_watchers':
      return t('explain.manage_watchers');
    case 'log_work':
      return t('explain.log_work', {
        hours: String(Math.round((Number(c.minutes ?? 0) / 60) * 100) / 100),
      });
    case 'else_branch':
      return t('explain.else_branch');
    case 'clone_card':
      return t('explain.clone_card');
    case 'link_issues':
      return t('explain.link_issues', { key: show(c.issue_key) || '?' });
    case 'create_card':
      return t('explain.create_card');
    case 'create_sub_card':
      return t('explain.create_sub_card');
    case 'send_webhook':
      return t('explain.send_webhook', { host: host(c.url) || '?' });
    case 'send_email':
      return t('explain.send_email', {
        to: who(c.to) || show(c.to) || '?',
      });
    default:
      return t('explain.unknown_action');
  }
}

/** The rule as one plain sentence: "When …, set … and move …." */
export function explainRule(rule: RuleLike, lk: RuleLookups, t: T): string {
  const join = (steps: RuleLike['steps']) =>
    steps.reduce((text, s, i) => {
      // "One of them" reads as "or" between the conditions of that "if".
      const or =
        s.action_type === 'condition' &&
        steps[i - 1]?.action_type === 'condition' &&
        steps[i - 1].config.match === 'any';
      const glue = i === 0 ? '' : t(or ? 'explain.or' : 'explain.and');
      return text + glue + then(s, lk, t);
    }, '');
  // "Otherwise" is a turn in the sentence, not one more thing that happens.
  const parts: RuleLike['steps'][] = [[]];
  for (const s of rule.steps) {
    if (s.action_type === 'else_branch') parts.push([]);
    else parts[parts.length - 1].push(s);
  }
  const actions = parts
    .slice(1)
    .reduce(
      (text, part) => text + t('explain.otherwise', { actions: join(part) }),
      join(parts[0]),
    );
  return t('explain.sentence', {
    when: when(rule, lk, t),
    actions: actions || t('explain.nothing'),
  });
}

// ---- failed runs --------------------------------------------------------------------------------

type Reason = { key: string; values?: Record<string, string> };

const REASONS: [RegExp, (m: RegExpMatchArray) => Reason][] = [
  [/webhook url must use https/, () => ({ key: 'https' })],
  [/not a public address/, () => ({ key: 'private' })],
  [/could not resolve the webhook host/, () => ({ key: 'resolve' })],
  [/invalid webhook url/, () => ({ key: 'badUrl' })],
  [/webhook request failed/, () => ({ key: 'request' })],
  [/webhook payload too large/, () => ({ key: 'large' })],
  [/e-mail is not configured/, () => ({ key: 'noMail' })],
  [/recipient is not a member/, () => ({ key: 'recipient' })],
  [/e-mail body too long/, () => ({ key: 'mailLong' })],
  [
    /owner (?:no longer has access|cannot write)|no owner any more/,
    () => ({ key: 'owner' }),
  ],
  [/needs a card/, () => ({ key: 'needsCard' })],
  [/not in the list of that stage/, () => ({ key: 'stageList' })],
  [/no assignee field/, () => ({ key: 'noAssignee' })],
  [/needs `(\w+)`/, (m) => ({ key: 'needs', values: { what: m[1] } })],
];

/** What a failed run's error means and what to do about it, or `null` for an error we do not know. */
export function explainFailure(
  error: string | null | undefined,
  t: T,
): string | null {
  if (!error) return null;
  for (const [re, make] of REASONS) {
    const m = error.match(re);
    if (m) {
      const r = make(m);
      return t(`fail.${r.key}`, r.values);
    }
  }
  return null;
}

/** "3 of 10 runs failed: 2 × <reason>, 1 × <other>", or that all went well. */
export function summarizeRuns(
  runs: { status: string; error?: string | null }[],
  t: T,
): string {
  const failed = runs.filter((r) => r.status === 'failed');
  if (runs.length === 0) return t('fail.noRuns');
  if (failed.length === 0) return t('fail.allFine', { total: runs.length });
  const groups = new Map<string, number>();
  for (const r of failed) {
    const why = explainFailure(r.error, t) ?? r.error ?? t('fail.unknown');
    groups.set(why, (groups.get(why) ?? 0) + 1);
  }
  const list = [...groups.entries()]
    .sort((a, b) => b[1] - a[1])
    .map(([why, n]) => `${n} × ${why}`);
  return t('fail.summary', {
    failed: failed.length,
    total: runs.length,
    reasons: list.join(' · '),
  });
}

// ---- a sentence -> a rule ----------------------------------------------------------------------

export type DraftRule = {
  rule: RuleLike;
  understood: string[];
  unknown: string[];
};

const re = (s: string) => new RegExp(s, 'iu');
const W = String.raw`(?<![\p{L}\p{N}])`;
const E = String.raw`(?![\p{L}\p{N}])`;

function findMember(lk: RuleLookups, text: string) {
  return lk.members.find((m) => {
    const names = [
      `${m.first_name} ${m.last_name}`,
      m.first_name,
      m.last_name,
    ].filter((n) => n.length >= 3);
    return names.some((n) =>
      re(`${W}${n.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}${E}`).test(text),
    );
  });
}

function findStage(lk: RuleLookups, text: string) {
  return [...lk.stages]
    .sort((a, b) => b.name.length - a.name.length)
    .find((s) =>
      re(`${W}${s.name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}${E}`).test(text),
    );
}

/**
 * Turns a sentence into a rule draft: "When an issue is created, assign it to Anna and comment 'welcome'".
 * Rules, not a model: it knows the usual ways to say a trigger (created, commented, assigned,
 * moved to a status, a field changes to a value, a date arrives) and actions (assign, comment,
 * move, set a field), in English and German. What it did not understand is returned, so the
 * person can finish the rule in the builder. `null` when there is no trigger or no action.
 */
export function parseRuleText(text: string, lk: RuleLookups): DraftRule | null {
  // Quoted text is a comment, not words to read: park it.
  const quotes: string[] = [];
  const parked = text.replace(
    /["“„'‚]([^"”“'‘]+)["”“'‘]/gu,
    (_, q: string) => `§${quotes.push(q) - 1}§`,
  );
  const m = parked.match(
    re(
      `^\\s*(?:when|if|wenn|sobald)\\s+(.*?)\\s*(?:,|;|\\bthen\\b|\\bdann\\b|\\bsoll(?:en)?\\b|\\bshould\\b)\\s*(.+)$`,
    ),
  );
  if (!m) return null;
  const [, triggerText, actionText] = m;
  const understood: string[] = [];
  const unknown: string[] = [];

  let trigger: { type: string; config: Record<string, unknown> } | null = null;
  const stage = findStage(lk, triggerText);
  if (
    re(`${W}(?:unassigned|nicht mehr zugewiesen|entfernt)${E}`).test(
      triggerText,
    )
  ) {
    const who = findMember(lk, triggerText);
    trigger = {
      type: 'assignee_removed',
      config: who ? { user_id: who.user_id } : {},
    };
  } else if (re(`${W}(?:assigned|zugewiesen)${E}`).test(triggerText)) {
    const who = findMember(lk, triggerText);
    trigger = {
      type: 'assignee_added',
      config: who ? { user_id: who.user_id } : {},
    };
  } else if (
    re(`${W}(?:comment|comments|commented|kommentar|kommentiert)${E}`).test(
      triggerText,
    )
  ) {
    trigger = { type: 'comment_created', config: {} };
  } else if (re(`${W}(?:created|erstellt|angelegt)${E}`).test(triggerText)) {
    trigger = { type: 'card_created', config: {} };
  } else if (
    re(`${W}(?:due date|fällig\\w*)${E}`).test(triggerText) &&
    re(`${W}(?:arrives|reached|erreicht|ist erreicht|kommt)${E}`).test(
      triggerText,
    )
  ) {
    const due =
      lk.fields.find((f) => f.slug === 'due_at') ??
      lk.fields.find((f) => f.type === 'date' || f.type === 'date_time');
    trigger = due
      ? { type: 'date_arrives', config: { field: due.slug } }
      : null;
  } else if (
    stage &&
    re(`${W}(?:moves?|moved|verschoben|wechselt|geht|status)${E}`).test(
      triggerText,
    )
  ) {
    trigger = { type: 'stage_changed', config: { to: [stage.id] } };
  } else {
    const field = lk.fields.find((f) =>
      re(`${W}${f.name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}${E}`).test(
        triggerText,
      ),
    );
    const items =
      field && Array.isArray(field.items)
        ? (field.items as { item: unknown }[]).map((i) => String(i.item))
        : [];
    const to = items.find((i) =>
      re(`${W}${i.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}${E}`).test(
        triggerText,
      ),
    );
    if (field && /changes|changed|ändert|geändert/i.test(triggerText)) {
      trigger = {
        type: 'field_updated',
        config: { field: field.slug, ...(to ? { to } : {}) },
      };
    }
  }
  if (!trigger) return null;
  understood.push(triggerText.trim());

  const steps: RuleLike['steps'] = [];
  // A webhook takes the rest of the sentence: its address and text are not separate actions.
  const hook = re(`${W}webhook${E}`).test(actionText);
  if (hook) {
    const url = actionText.match(/https?:\/\/[^\s§"”]+/)?.[0] ?? '';
    const quoted = actionText.match(/§(\d+)§/);
    const text =
      (quoted ? quotes[Number(quoted[1])] : undefined) ??
      actionText.match(
        /.*(?:\bund\b|\band\b)\s+(.+?)(?:\s+(?:string|text))?\s*$/s,
      )?.[1] ??
      '';
    steps.push({
      action_type: 'send_webhook',
      config: webhookConfig(url, text),
    });
    understood.push(actionText.replace(/§\d+§/g, '').trim());
  }
  // Actions are split at commas, "and" and "then", after the quotes are parked.
  for (const raw of (hook ? '' : actionText).split(
    re(`\\s*(?:,|;|\\band\\b|\\bthen\\b|\\bund\\b|\\bdann\\b)\\s*`),
  )) {
    const clause = raw.trim();
    if (!clause) continue;
    const quoted = clause.match(/§(\d+)§/);
    const q = quoted ? quotes[Number(quoted[1])] : undefined;
    let step: RuleLike['steps'][number] | null = null;
    const who = findMember(lk, clause);
    const st = findStage(lk, clause);
    if (re(`${W}(?:comment|kommentier\\w*|kommentar)${E}`).test(clause) && q) {
      step = { action_type: 'create_comment', config: { content: q } };
    } else if (re(`${W}(?:assign|zuweisen|weise)${E}`).test(clause) && who) {
      step = { action_type: 'change_assignee', config: { add: [who.user_id] } };
    } else if (
      st &&
      re(`${W}(?:move|moves|set|transition|verschiebe|setze|status)${E}`).test(
        clause,
      )
    ) {
      step = { action_type: 'set_stage', config: { stage_id: st.id } };
    } else {
      const field = lk.fields.find((f) =>
        re(`${W}${f.name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}${E}`).test(
          clause,
        ),
      );
      const items =
        field && Array.isArray(field.items)
          ? (field.items as { item: unknown }[]).map((i) => String(i.item))
          : [];
      const value = items.find((i) =>
        re(`${W}${i.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}${E}`).test(clause),
      );
      if (field && value && /\bset\b|setze|\bto\b|auf/i.test(clause)) {
        step = {
          action_type: 'set_field',
          config: {
            field: field.slug,
            value: field.multiple ? [value] : value,
          },
        };
      }
    }
    if (step) {
      steps.push(step);
      understood.push(clause.replace(/§\d+§/g, q ? `"${q}"` : ''));
    } else {
      unknown.push(clause.replace(/§\d+§/g, q ? `"${q}"` : ''));
    }
  }
  if (steps.length === 0) return null;
  return {
    rule: { trigger_type: trigger.type, trigger_config: trigger.config, steps },
    understood,
    unknown,
  };
}

/** A webhook that sends the whole issue as JSON, and a text next to it. */
function webhookConfig(
  url: string,
  text: string,
  more: {
    withIssue?: boolean;
    method?: string;
    headers?: unknown;
    wait?: boolean;
  } = {},
) {
  const t = text.trim();
  const parts = [
    ...(more.withIssue === false ? [] : ['"issue": {{issue}}']),
    ...(t ? [`"text": ${JSON.stringify(t)}`] : []),
  ];
  return {
    url,
    method: more.method ?? 'POST',
    // Only the issue: Jira's "Issue data"; otherwise text of one's own that holds it.
    ...(parts.length === 1 && !t && more.withIssue !== false
      ? { mode: 'issue' }
      : { mode: 'custom', body: `{${parts.join(', ')}}` }),
    ...(Array.isArray(more.headers) && more.headers.length
      ? { headers: more.headers }
      : {}),
    ...(more.wait === false ? { wait: false } : {}),
  };
}

// ---- the model's draft (names) -> a rule (ids) --------------------------------------------------

/** What the server returns for a sentence: the model's rule, with names where the builder has ids. */
export type ModelDraft = {
  name: string;
  trigger_type: string;
  trigger_config: Record<string, unknown>;
  steps: { action_type: string; config: Record<string, unknown> }[];
};

const norm = (s: unknown) =>
  String(s ?? '')
    .trim()
    .toLowerCase();

/** The best match for a name in a list: the same text, else one that contains the other. */
function byName<T>(list: T[], name: unknown, label: (x: T) => string[]) {
  const n = norm(name);
  if (!n) return undefined;
  return (
    list.find((x) => label(x).some((l) => norm(l) === n)) ??
    list.find((x) =>
      label(x).some(
        (l) =>
          norm(l).length >= 3 && (norm(l).includes(n) || n.includes(norm(l))),
      ),
    )
  );
}

/**
 * Turns the model's draft into a rule the builder can edit: names become ids (a status, a person, a
 * field and the value of a select). What does not match anything the project has is left out and
 * reported, so the person sees what is missing instead of a rule that quietly does something else.
 */
export function resolveDraft(
  draft: ModelDraft,
  lk: RuleLookups,
): DraftRule | null {
  const unknown: string[] = [];
  const understood: string[] = [];
  const stage = (n: unknown) => byName(lk.stages, n, (s) => [s.name]);
  const member = (n: unknown) =>
    byName(lk.members, n, (m) => [
      `${m.first_name} ${m.last_name}`,
      m.first_name,
      m.last_name,
    ]);
  const field = (n: unknown) => byName(lk.fields, n, (f) => [f.name, f.slug]);
  const itemsOf = (f: (typeof lk.fields)[number]) =>
    Array.isArray(f.items)
      ? (f.items as { item: unknown }[]).map((i) => String(i.item))
      : [];
  /** A value for a field: a person's id, or the select option it names, else the text itself. */
  const valueFor = (f: (typeof lk.fields)[number] | undefined, v: unknown) => {
    if (f?.type === 'user') return member(v)?.user_id;
    const opt = f ? byName(itemsOf(f), v, (o) => [o]) : undefined;
    const val = opt ?? v;
    return f?.multiple ? [val] : val;
  };

  const tc = draft.trigger_config;
  let config: Record<string, unknown> = {};
  switch (draft.trigger_type) {
    case 'stage_changed': {
      const to = tc.to ? stage(tc.to) : undefined;
      const from = tc.from ? stage(tc.from) : undefined;
      if (tc.to && !to) unknown.push(String(tc.to));
      if (tc.from && !from) unknown.push(String(tc.from));
      config = {
        ...(to ? { to: [to.id] } : {}),
        ...(from ? { from: [from.id] } : {}),
      };
      break;
    }
    case 'field_updated': {
      const f = field(tc.field);
      if (!f) unknown.push(String(tc.field ?? ''));
      else {
        const to = tc.to ? valueFor(f, tc.to) : undefined;
        config = { field: f.slug, ...(to !== undefined ? { to } : {}) };
      }
      break;
    }
    case 'assignee_added': {
      const m = tc.user ? member(tc.user) : undefined;
      if (tc.user && !m) unknown.push(String(tc.user));
      config = m ? { user_id: m.user_id } : {};
      break;
    }
    case 'scheduled': {
      const st = tc.stage ? stage(tc.stage) : undefined;
      if (tc.stage && !st) unknown.push(String(tc.stage));
      const at = String(tc.at ?? '');
      config = {
        every: ['hour', 'day', 'week', 'month'].includes(String(tc.every))
          ? tc.every
          : 'day',
        at: /^\d{1,2}:\d{2}$/.test(at) ? at.padStart(5, '0') : '08:00',
        ...(typeof tc.weekday === 'number' ? { weekday: tc.weekday } : {}),
        ...(typeof tc.day === 'number' ? { day: tc.day } : {}),
        ...(st ? { stage_id: st.id } : {}),
      };
      break;
    }
    case 'date_arrives': {
      const f = field(tc.field) ?? lk.fields.find((x) => x.slug === 'due_at');
      if (!f) return null;
      config = {
        field: f.slug,
        ...(typeof tc.offset_minutes === 'number'
          ? { offset_minutes: tc.offset_minutes }
          : {}),
      };
      break;
    }
    default:
      break;
  }
  understood.push(draft.trigger_type);

  const steps: RuleLike['steps'] = [];
  for (const s of draft.steps) {
    const c = s.config;
    let step: RuleLike['steps'][number] | null = null;
    switch (s.action_type) {
      case 'condition': {
        const isStage =
          norm(c.field) === 'stage' || (!!stage(c.field) && !field(c.field));
        const f = isStage ? undefined : field(c.field);
        if (!isStage && !f) break;
        const value = isStage
          ? stage(c.value)?.id
          : f && ['is_empty', 'is_not_empty'].includes(String(c.operator))
            ? undefined
            : valueFor(f, c.value);
        step = {
          action_type: 'condition',
          config: {
            field: isStage ? 'stage' : f!.slug,
            operator: c.operator,
            ...(value !== undefined
              ? { value: Array.isArray(value) ? value[0] : value }
              : {}),
          },
        };
        break;
      }
      case 'set_stage': {
        const st = stage(c.stage);
        if (st)
          step = { action_type: 'set_stage', config: { stage_id: st.id } };
        break;
      }
      case 'set_field': {
        const f = field(c.field);
        const v = f ? valueFor(f, c.value) : undefined;
        if (f && v !== undefined)
          step = {
            action_type: 'set_field',
            config: { field: f.slug, value: v },
          };
        break;
      }
      case 'change_assignee': {
        const add = c.add ? member(c.add) : undefined;
        const remove = c.remove ? member(c.remove) : undefined;
        if (add || remove)
          step = {
            action_type: 'change_assignee',
            config: {
              ...(add ? { add: [add.user_id] } : {}),
              ...(remove ? { remove: [remove.user_id] } : {}),
            },
          };
        break;
      }
      case 'create_comment':
        step = {
          action_type: 'create_comment',
          config: { content: String(c.content ?? '') },
        };
        break;
      case 'create_sub_card':
        step = {
          action_type: 'create_sub_card',
          config: { data: { title: String(c.title ?? '') } },
        };
        break;
      case 'send_email': {
        const to = member(c.to);
        if (to)
          step = {
            action_type: 'send_email',
            config: {
              to: to.user_id,
              subject: String(c.subject ?? ''),
              body: String(c.body ?? ''),
            },
          };
        break;
      }
      case 'send_webhook':
        step = {
          action_type: 'send_webhook',
          config: webhookConfig(String(c.url ?? ''), String(c.text ?? ''), {
            withIssue: c.with_issue !== false,
            method: typeof c.method === 'string' ? c.method : undefined,
            headers: c.headers,
            wait: c.wait === false ? false : undefined,
          }),
        };
        break;
      case 'manage_watchers': {
        const who = (n: unknown) => {
          const word = String(n ?? '')
            .replace('$', '')
            .toLowerCase();
          if (['reporter', 'assignee', 'initiator'].includes(word))
            return `$${word}`;
          return n ? member(n)?.user_id : undefined;
        };
        const add = who(c.add);
        const remove = who(c.remove);
        if (add || remove)
          step = {
            action_type: 'manage_watchers',
            config: {
              ...(add ? { add: [add] } : {}),
              ...(remove ? { remove: [remove] } : {}),
            },
          };
        break;
      }
      case 'log_work':
        step = {
          action_type: 'log_work',
          config: {
            ...(c.minutes ? { minutes: Number(c.minutes) } : {}),
            comment: String(c.comment ?? ''),
          },
        };
        break;
      case 'log_action':
        step = {
          action_type: 'log_action',
          config: { message: String(c.message ?? '') },
        };
        break;
      case 'else_branch':
      case 'clone_card':
      case 'delete_issue':
        step = { action_type: s.action_type, config: {} };
        break;
      case 'link_issues':
        if (c.issue_key)
          step = {
            action_type: 'link_issues',
            config: {
              link_type: ['blocks', 'duplicates', 'relates'].includes(
                String(c.link_type),
              )
                ? c.link_type
                : 'relates',
              issue_key: String(c.issue_key),
            },
          };
        break;
      default:
        break;
    }
    const label = `${s.action_type}: ${Object.values(c).map(String).join(' ').slice(0, 60)}`;
    if (step) {
      steps.push(step);
      understood.push(label);
    } else unknown.push(label);
  }
  if (steps.length === 0) return null;
  return {
    rule: { trigger_type: draft.trigger_type, trigger_config: config, steps },
    understood,
    unknown,
  };
}

/** Whether the rule names a status. A status belongs to one board, so such a rule is limited to it. */
export function usesStatus(rule: {
  trigger_type: string;
  trigger_config: unknown;
  steps: { config: unknown }[];
}): boolean {
  const t = (rule.trigger_config ?? {}) as Record<string, unknown>;
  if (rule.trigger_type === 'stage_changed' && (t.to || t.from)) return true;
  if (t.stage_id) return true;
  return rule.steps.some((s) => {
    const c = (s.config ?? {}) as Record<string, unknown>;
    return Boolean(c.stage_id) || c.field === 'stage';
  });
}
