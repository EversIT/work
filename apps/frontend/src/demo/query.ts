// Queries in the demo: a small evaluator for the core of the query language (conditions joined with
// AND, OR and NOT; = != < <= > >= ~ !~, IN, NOT IN, IS [NOT] EMPTY; currentUser(); ORDER BY) over
// the made-up data. The server's compiler does much more (history, functions, typed fields);
// what the demo cannot evaluate it leaves out of the condition rather than failing.
import { isKeyword, tokenize, type Token } from '../lib/query-lang';

/** A field's values for a row, as text; `undefined`: no such field. */
export type Getter<T> = (row: T, field: string) => string[] | undefined;

type Clause = {
  not: boolean;
  field: string;
  op: string;
  values: string[];
  start: number;
  end: number;
};

export type Parsed = {
  /** Alternatives (OR) of conditions that must all hold (AND). */
  groups: Clause[][];
  order: { field: string; desc: boolean }[];
};

export type DemoError = { message: string; start: number; end: number };

const kw = (t: Token | undefined, w: string) =>
  !!t && t.kind === 'word' && t.value.toLowerCase() === w;

/** Parses a query; `me` stands in for `currentUser()`. */
export function parseDemo(src: string, me: string): Parsed | DemoError {
  const toks = tokenize(src);
  const bad = (t: Token | undefined, message: string): DemoError => ({
    message,
    start: t?.start ?? Array.from(src).length,
    end: t?.end ?? Array.from(src).length,
  });
  const err = toks.find((t) => t.kind === 'error');
  if (err) return bad(err, 'the quoted text is not closed');
  const groups: Clause[][] = [[]];
  const order: Parsed['order'] = [];
  let i = 0;
  const value = (): string | null => {
    const t = toks[i];
    if (!t || (t.kind !== 'word' && t.kind !== 'string')) return null;
    i++;
    // A function: currentUser() is the demo user; others are skipped.
    if (toks[i]?.kind === 'lparen') {
      let depth = 0;
      for (; i < toks.length; i++) {
        if (toks[i].kind === 'lparen') depth++;
        if (toks[i].kind === 'rparen' && --depth === 0) break;
      }
      i++;
      return t.value.toLowerCase() === 'currentuser' ? me : '';
    }
    return t.value;
  };
  while (i < toks.length) {
    const t = toks[i];
    if (kw(t, 'order')) {
      i++;
      if (!kw(toks[i], 'by')) return bad(toks[i], 'expected BY after ORDER');
      i++;
      while (toks[i]) {
        const f = toks[i++];
        let desc = false;
        if (kw(toks[i], 'desc')) {
          desc = true;
          i++;
        } else if (kw(toks[i], 'asc')) i++;
        order.push({ field: f.value, desc });
        if (toks[i]?.kind === 'comma') i++;
        else break;
      }
      if (toks[i]) return bad(toks[i], 'unexpected text after ORDER BY');
      break;
    }
    if (kw(t, 'and') || t.kind === 'lparen' || t.kind === 'rparen') {
      i++;
      continue;
    }
    if (kw(t, 'or')) {
      groups.push([]);
      i++;
      continue;
    }
    let not = false;
    while (kw(toks[i], 'not')) {
      not = !not;
      i++;
    }
    const f = toks[i];
    if (!f || (f.kind !== 'word' && f.kind !== 'string') || isKeyword(f.value))
      return bad(f, 'expected a field name');
    i++;
    const o = toks[i];
    let op = '';
    if (o?.kind === 'op') {
      op = o.value;
      i++;
    } else if (kw(o, 'in')) {
      op = 'in';
      i++;
    } else if (kw(o, 'not') && kw(toks[i + 1], 'in')) {
      op = 'not in';
      i += 2;
    } else if (kw(o, 'is')) {
      i++;
      op = kw(toks[i], 'not') ? 'is not' : 'is';
      if (op === 'is not') i++;
      if (!kw(toks[i], 'empty') && !kw(toks[i], 'null'))
        return bad(toks[i], 'expected EMPTY');
      i++;
    } else if (kw(o, 'was') || kw(o, 'changed')) {
      // The demo keeps no history: the condition is left out.
      while (
        toks[i] &&
        !kw(toks[i], 'and') &&
        !kw(toks[i], 'or') &&
        !kw(toks[i], 'order')
      )
        i++;
      continue;
    } else return bad(o, 'expected an operator');
    const values: string[] = [];
    if (op === 'in' || op === 'not in') {
      if (toks[i]?.kind !== 'lparen') {
        // A function standing for a list: left out.
        value();
        continue;
      }
      i++;
      while (toks[i] && toks[i].kind !== 'rparen') {
        if (toks[i].kind === 'comma') {
          i++;
          continue;
        }
        const v = value();
        if (v === null) return bad(toks[i], 'expected a value');
        values.push(v);
      }
      if (!toks[i]) return bad(undefined, 'expected `)`');
      i++;
    } else if (op !== 'is' && op !== 'is not') {
      if (kw(toks[i], 'empty') || kw(toks[i], 'null')) {
        op = op === '!=' ? 'is not' : 'is';
        i++;
      } else {
        const v = value();
        if (v === null) return bad(toks[i], 'expected a value');
        if (v === '' && toks[i - 1]?.kind === 'rparen') continue;
        values.push(v);
      }
    }
    groups[groups.length - 1].push({
      not,
      field: f.value,
      op,
      values: values.map((v) => v.toLowerCase()),
      start: f.start,
      end: f.end,
    });
  }
  return { groups: groups.filter((g) => g.length), order };
}

/** `-7d`, `2w`, dates: a time to compare with, or null. */
function time(v: string): number | null {
  const rel = /^([+-]?\d+)([mhdwMy])$/.exec(v);
  if (rel) {
    const n = Number(rel[1]);
    const ms = { m: 6e4, h: 36e5, d: 864e5, w: 6048e5, M: 2592e6, y: 31536e6 }[
      rel[2] as 'm'
    ];
    return Date.now() + n * ms;
  }
  const t = Date.parse(v);
  return Number.isNaN(t) ? null : t;
}

function compare(a: string, b: string): number | null {
  const [x, y] = [Number(a), Number(b)];
  if (a !== '' && b !== '' && !Number.isNaN(x) && !Number.isNaN(y))
    return x - y;
  const [s, u] = [time(a), time(b)];
  return s !== null && u !== null ? s - u : null;
}

function holds(vals: string[], c: Clause): boolean {
  const v = vals.map((x) => x.toLowerCase());
  const like = (x: string, p: string) =>
    new RegExp(
      p
        .replace(/[.+^${}()|[\]\\]/g, '\\$&')
        .replace(/\*/g, '.*')
        .replace(/\?/g, '.'),
    ).test(x);
  switch (c.op) {
    case '=':
    case 'in':
      return v.some((x) => c.values.includes(x));
    case '!=':
    case '<>':
    case 'not in':
      return v.length > 0 && !v.some((x) => c.values.includes(x));
    case '~':
      return v.some((x) => like(x, c.values[0] ?? ''));
    case '!~':
      return !v.some((x) => like(x, c.values[0] ?? ''));
    case 'is':
      return v.length === 0;
    case 'is not':
      return v.length > 0;
    default: {
      const d = v
        .map((x) => compare(x, c.values[0] ?? ''))
        .find((x) => x !== null);
      if (d === undefined || d === null) return false;
      return c.op === '<'
        ? d < 0
        : c.op === '<='
          ? d <= 0
          : c.op === '>'
            ? d > 0
            : d >= 0;
    }
  }
}

/** The first field the getter does not know, as an error. */
export function unknownField<T>(
  p: Parsed,
  sample: T | undefined,
  get: Getter<T>,
): DemoError | null {
  if (sample === undefined) return null;
  for (const c of p.groups.flat())
    if (get(sample, c.field) === undefined)
      return {
        message: `there is no field \`${c.field}\``,
        start: c.start,
        end: c.end,
      };
  return null;
}

export function runDemo<T>(rows: T[], p: Parsed, get: Getter<T>): T[] {
  const out = p.groups.length
    ? rows.filter((r) =>
        p.groups.some((g) =>
          g.every((c) => holds(get(r, c.field) ?? [], c) !== c.not),
        ),
      )
    : [...rows];
  for (const o of [...p.order].reverse()) {
    out.sort((a, b) => {
      const [x, y] = [get(a, o.field)?.[0] ?? '', get(b, o.field)?.[0] ?? ''];
      const d = compare(x, y) ?? x.localeCompare(y);
      return o.desc ? -d : d;
    });
  }
  return out;
}
