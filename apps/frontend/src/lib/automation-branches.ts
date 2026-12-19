// A rule is one list of steps. An `else_branch` marker in it splits what a condition guards from
// what runs otherwise; followed by conditions it is an "else if". The builder shows all of it as
// one "If / Else" block.

export type Arm = {
  /** The marker that opens the arm, or -1 for the "If". */
  marker: number;
  /** The conditions of the arm; none for the final "Else". */
  conditions: number[];
  /** The steps that run when the arm is taken. */
  steps: number[];
};

export type Branches = {
  /** Where the block starts: the first condition. Steps before it always run. */
  at: number;
  /** "If", every "Else if", and the "Else" when there is one. */
  arms: Arm[];
};

const range = (from: number, to: number) =>
  Array.from({ length: Math.max(0, to - from) }, (_, i) => from + i);

/** The block of a rule, or null for a rule without a condition. */
export function branches(steps: { action_type: string }[]): Branches | null {
  const at = steps.findIndex((s) => s.action_type === 'condition');
  if (at < 0) return null;
  const markers = steps.flatMap((s, i) =>
    i > at && s.action_type === 'else_branch' ? [i] : [],
  );
  const arms = [-1, ...markers].map((marker, n) => {
    const from = marker < 0 ? at : marker + 1;
    const to = markers[n] ?? steps.length;
    let first = from;
    while (first < to && steps[first].action_type === 'condition') first++;
    return { marker, conditions: range(from, first), steps: range(first, to) };
  });
  return { at, arms };
}

/** The final "Else" of a block: the arm without a condition. */
export function elseArm(block: Branches | null): Arm | undefined {
  return block?.arms.find((a) => a.marker >= 0 && a.conditions.length === 0);
}

/** Whether a marker has lost its branch: nothing after it (an empty "Else" is no "Else"). */
export function emptyElse(steps: { action_type: string }[]): boolean {
  return steps[steps.length - 1]?.action_type === 'else_branch';
}
