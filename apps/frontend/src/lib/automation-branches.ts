// A rule is one list of steps. An `else_branch` marker in it splits what a condition guards from
// what runs otherwise; the builder shows all of it as one "If / Else" block.

export type Branches = {
  /** Where the block starts: the first condition. Steps before it always run. */
  at: number;
  /** The conditions of the block's "If" (all have to be true). */
  conditions: number[];
  /** The steps of "Then". */
  yes: number[];
  /** The marker between "Then" and "Else", or -1 while there is no "Else". */
  elseAt: number;
  /** The steps of "Else". */
  otherwise: number[];
};

const range = (from: number, to: number) =>
  Array.from({ length: Math.max(0, to - from) }, (_, i) => from + i);

/** The block of a rule, or null for a rule without a condition. */
export function branches(steps: { action_type: string }[]): Branches | null {
  const at = steps.findIndex((s) => s.action_type === 'condition');
  if (at < 0) return null;
  let first = at;
  while (steps[first]?.action_type === 'condition') first++;
  const elseAt = steps.findIndex(
    (s, i) => i > at && s.action_type === 'else_branch',
  );
  return {
    at,
    conditions: range(at, first),
    yes: range(first, elseAt < 0 ? steps.length : elseAt),
    elseAt,
    otherwise: elseAt < 0 ? [] : range(elseAt + 1, steps.length),
  };
}

/** Whether a marker has lost its branch: nothing after it (an empty "Else" is no "Else"). */
export function emptyElse(steps: { action_type: string }[]): boolean {
  return steps[steps.length - 1]?.action_type === 'else_branch';
}
