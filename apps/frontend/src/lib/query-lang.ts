/**
 * The query language in the browser: splitting a query into tokens for highlighting, and working
 * out what fits at the cursor for suggestions. The server parses and checks queries; this only
 * has to agree with it on where words begin and end (see the backend's `domain/query/syntax.rs`).
 */

export type TokenKind =
  'word' | 'string' | 'op' | 'lparen' | 'rparen' | 'comma' | 'error';

export type Token = {
  kind: TokenKind;
  /** The text as written, quotes included. */
  text: string;
  /** The value: a string without its quotes and escapes. */
  value: string;
  start: number;
  end: number;
};

/** Keywords of the language, lower case. */
export const KEYWORDS = [
  'and',
  'or',
  'not',
  'in',
  'is',
  'empty',
  'null',
  'order',
  'by',
  'asc',
  'desc',
  'was',
  'changed',
  'from',
  'to',
  'after',
  'before',
  'on',
  'during',
];

export const isKeyword = (w: string) => KEYWORDS.includes(w.toLowerCase());

const OPERATOR = /^(!=|!~|<=|>=|<>|=|~|<|>)/;
const WORD_STOP = /[\s=!<>~(),"']/;

/**
 * Splits a query into tokens. Positions count characters (code points), like the server's, so
 * its error ranges line up.
 */
export function tokenize(src: string): Token[] {
  const chars = Array.from(src);
  const out: Token[] = [];
  let i = 0;
  while (i < chars.length) {
    const c = chars[i];
    if (/\s/.test(c)) {
      i++;
      continue;
    }
    const start = i;
    const rest = chars.slice(i, i + 2).join('');
    const op = OPERATOR.exec(rest);
    if (c === '(' || c === ')' || c === ',') {
      out.push({
        kind: c === '(' ? 'lparen' : c === ')' ? 'rparen' : 'comma',
        text: c,
        value: c,
        start,
        end: start + 1,
      });
      i++;
    } else if (op) {
      out.push({
        kind: 'op',
        text: op[1],
        value: op[1],
        start,
        end: start + op[1].length,
      });
      i += op[1].length;
    } else if (c === '!') {
      out.push({ kind: 'error', text: c, value: c, start, end: start + 1 });
      i++;
    } else if (c === '"' || c === "'") {
      let value = '';
      i++;
      let closed = false;
      while (i < chars.length) {
        if (chars[i] === '\\' && i + 1 < chars.length) {
          value += chars[i + 1];
          i += 2;
        } else if (chars[i] === c) {
          i++;
          closed = true;
          break;
        } else {
          value += chars[i];
          i++;
        }
      }
      out.push({
        kind: closed ? 'string' : 'error',
        text: chars.slice(start, i).join(''),
        value,
        start,
        end: i,
      });
    } else {
      while (i < chars.length && !WORD_STOP.test(chars[i])) i++;
      const text = chars.slice(start, i).join('');
      out.push({ kind: 'word', text, value: text, start, end: i });
    }
  }
  return out;
}

/** Writes a name or value so the parser reads it back as one: quoted when it has to be. */
export function quote(s: string): string {
  if (s !== '' && !WORD_STOP.test(s) && !isKeyword(s)) return s;
  return `"${s.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;
}

// ---- catalog --------------------------------------------------------------------------------

export type CatalogField = {
  name: string;
  aliases: string[];
  source: string;
  type: string;
  operators: string[];
  history: boolean;
  sortable: boolean;
  values: string[];
};

export type Catalog = {
  fields: CatalogField[];
  users: { id: string; name: string; email: string }[];
  functions: { name: string; kind: string; signature: string }[];
};

export function findField(
  cat: Catalog,
  name: string,
): CatalogField | undefined {
  const n = name.toLowerCase();
  return (
    cat.fields.find((f) => f.name.toLowerCase() === n) ??
    cat.fields.find((f) => f.aliases.some((a) => a.toLowerCase() === n))
  );
}

/** Which functions give values for a field of this type. */
function functionKinds(type: string): string[] {
  if (type === 'user') return ['user'];
  if (type === 'datetime' || type === 'date' || type === 'date_time')
    return ['date'];
  if (type === 'sprint') return ['sprint'];
  if (type === 'key' || type === 'issue') return ['issue'];
  if (type === 'asset') return ['asset'];
  if (type === 'object_type') return ['object_type'];
  return [];
}

// ---- highlighting ---------------------------------------------------------------------------

export type Role =
  | 'field'
  | 'operator'
  | 'keyword'
  | 'value'
  | 'string'
  | 'function'
  | 'punct'
  | 'error';

/** What each token is, for colouring: fields, operators, keywords, values. */
export function roles(tokens: Token[]): Role[] {
  const out: Role[] = [];
  place(tokens, { fields: [], users: [], functions: [] }, out);
  return out;
}

// ---- suggestions ----------------------------------------------------------------------------

export type Suggestion = {
  /** What the list shows. */
  label: string;
  /** What replaces the word at the cursor. */
  insert: string;
  kind: 'field' | 'operator' | 'keyword' | 'value' | 'function';
  detail?: string;
};

export type Suggestions = {
  /** The range the chosen suggestion replaces. */
  from: number;
  to: number;
  items: Suggestion[];
};

type Place =
  | { at: 'field'; orderBy: boolean }
  | { at: 'operator'; field?: CatalogField; only?: string[] }
  | { at: 'value'; field?: CatalogField; list: boolean }
  | { at: 'after'; history: boolean }
  | { at: 'by' }
  | { at: 'direction' }
  | { at: 'none' };

type State =
  | 'field'
  | 'order'
  | 'op'
  | 'opNot'
  | 'opIs'
  | 'value'
  | 'listOpen'
  | 'list'
  | 'listSep'
  | 'after'
  | 'direction';

/**
 * Works out what may come after `tokens` (the tokens before the cursor). With `out`, also records
 * the role of every token, for highlighting.
 */
function place(tokens: Token[], cat: Catalog, out?: Role[]): Place {
  let s: State = 'field';
  let field: CatalogField | undefined;
  let valueField: CatalogField | undefined;
  let history = false;
  let orderBy = false;
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    const w = t.kind === 'word' ? t.value.toLowerCase() : '';
    const named = t.kind === 'word' || t.kind === 'string';
    const value: Role = t.kind === 'string' ? 'string' : 'value';
    let role: Role =
      t.kind === 'op'
        ? 'operator'
        : t.kind === 'error'
          ? 'error'
          : named
            ? value
            : 'punct';
    // A function call where a value goes: skip it to its closing parenthesis.
    if (
      (s === 'value' || s === 'list' || s === 'listOpen') &&
      t.kind === 'word' &&
      !isKeyword(t.value) &&
      tokens[i + 1]?.kind === 'lparen'
    ) {
      out?.push('function');
      let depth = 0;
      for (i++; i < tokens.length; i++) {
        const a = tokens[i];
        out?.push(
          a.kind === 'string'
            ? 'string'
            : a.kind === 'word'
              ? 'value'
              : 'punct',
        );
        if (a.kind === 'lparen') depth++;
        if (a.kind === 'rparen' && --depth === 0) break;
      }
      if (i >= tokens.length) return { at: 'none' };
      s = s === 'list' ? 'listSep' : 'after';
      continue;
    }
    switch (s) {
      case 'field':
        if (w === 'order') {
          s = 'order';
          role = 'keyword';
        } else if (w === 'not') role = 'keyword';
        else if (t.kind === 'lparen') {
          /* stays */
        } else if (named) {
          field = findField(cat, t.value);
          history = false;
          s = orderBy ? 'direction' : 'op';
          role = 'field';
        }
        break;
      case 'order':
        if (w === 'by') {
          orderBy = true;
          s = 'field';
          role = 'keyword';
        }
        break;
      case 'op':
        valueField = field;
        if (['in', 'not', 'is', 'was', 'changed'].includes(w))
          role = 'operator';
        if (t.kind === 'op') s = 'value';
        else if (w === 'in') s = 'listOpen';
        else if (w === 'not') s = 'opNot';
        else if (w === 'is') s = 'opIs';
        else if (w === 'was') {
          history = true;
          s = 'value';
        } else if (w === 'changed') {
          history = true;
          s = 'after';
        }
        break;
      case 'opNot':
        if (w === 'in') {
          s = 'listOpen';
          role = 'operator';
        }
        break;
      case 'opIs':
        if (w === 'not') role = 'operator';
        if (w === 'empty' || w === 'null') {
          s = 'after';
          role = 'keyword';
        }
        break;
      case 'value':
        if (history && (w === 'not' || w === 'in')) {
          role = 'operator';
          if (w === 'in') s = 'listOpen';
        } else if (t.kind === 'lparen') s = 'list';
        else if (named) {
          s = 'after';
          if (w === 'empty' || w === 'null') role = 'keyword';
        }
        break;
      case 'listOpen':
        if (t.kind === 'lparen') s = 'list';
        break;
      case 'list':
        if (named) {
          s = 'listSep';
          if (w === 'empty' || w === 'null') role = 'keyword';
        }
        break;
      case 'listSep':
        if (t.kind === 'comma') s = 'list';
        else if (t.kind === 'rparen') s = 'after';
        break;
      case 'after':
        if (isKeyword(w)) role = 'keyword';
        if (w === 'and' || w === 'or') {
          s = 'field';
          history = false;
        } else if (w === 'order') s = 'order';
        else if (history && (w === 'from' || w === 'to')) {
          valueField = field;
          s = 'value';
        } else if (history && w === 'by') {
          valueField = findField(cat, 'creator');
          s = 'value';
        } else if (history && ['after', 'before', 'on'].includes(w)) {
          valueField = findField(cat, 'created');
          s = 'value';
        } else if (history && w === 'during') {
          valueField = findField(cat, 'created');
          s = 'listOpen';
        }
        break;
      case 'direction':
        if (isKeyword(w)) role = 'keyword';
        if (t.kind === 'comma') s = 'field';
        break;
    }
    out?.push(role);
  }
  switch (s) {
    case 'field':
      return { at: 'field', orderBy };
    case 'order':
      return { at: 'by' };
    case 'op':
      return { at: 'operator', field };
    case 'opNot':
      return { at: 'operator', field, only: ['IN'] };
    case 'opIs':
      return { at: 'operator', field, only: ['EMPTY', 'NOT EMPTY'] };
    case 'value':
      return { at: 'value', field: valueField, list: false };
    case 'listOpen':
      return { at: 'operator', field, only: ['('] };
    case 'list':
      return { at: 'value', field: valueField, list: true };
    case 'listSep':
      return { at: 'none' };
    case 'after':
      return { at: 'after', history };
    case 'direction':
      return { at: 'direction' };
  }
}

const OP_DETAIL: Record<string, string> = {
  '~': 'contains',
  '!~': 'does not contain',
};

function startsWith(s: string, prefix: string) {
  return s.toLowerCase().startsWith(prefix.toLowerCase());
}

function words(s: string, prefix: string) {
  // "pro" finds "In Progress" too.
  return (
    startsWith(s, prefix) ||
    s
      .toLowerCase()
      .split(/[\s._-]+/)
      .some((w) => w.startsWith(prefix.toLowerCase()))
  );
}

/**
 * What fits at `cursor`: field names, operators, values or keywords, filtered by the word being
 * typed. `limit` caps the list.
 */
export function suggest(
  src: string,
  cursor: number,
  cat: Catalog,
  limit = 12,
): Suggestions {
  const all = tokenize(src);
  // The word under the cursor (if any) is what is being typed: it is replaced, not kept.
  const current = all.find(
    (t) =>
      t.start < cursor &&
      cursor <= t.end &&
      (t.kind === 'word' || t.kind === 'string' || t.kind === 'error'),
  );
  const before = all.filter((t) => t.end <= (current ? current.start : cursor));
  const prefix = current
    ? Array.from(current.text)
        .slice(0, cursor - current.start)
        .join('')
        .replace(/^["']/, '')
    : '';
  const from = current ? current.start : cursor;
  const to = current ? current.end : cursor;
  const p = place(before, cat);
  let items: Suggestion[] = [];

  if (p.at === 'field') {
    const fields = cat.fields.filter((f) => !p.orderBy || f.sortable);
    items = fields
      .filter(
        (f) =>
          !prefix ||
          words(f.name, prefix) ||
          f.aliases.some((a) => startsWith(a, prefix)),
      )
      .map((f) => ({
        label: f.name,
        insert: quote(f.name),
        kind: 'field' as const,
        detail: f.type,
      }));
    if (!p.orderBy)
      for (const k of ['NOT', 'ORDER BY'])
        if (prefix && startsWith(k, prefix))
          items.push({ label: k, insert: k, kind: 'keyword' });
  } else if (p.at === 'operator') {
    const ops = p.only ?? [
      ...(p.field?.operators ?? ['=', '!=', 'in', 'not in']),
      ...(p.field?.history ? ['was', 'was not', 'was in', 'changed'] : []),
    ];
    items = ops
      .map((o) => {
        const label = /^[a-z]/.test(o) ? o.toUpperCase() : o;
        const insert =
          label === 'IS'
            ? 'IS EMPTY'
            : label === 'IS NOT'
              ? 'IS NOT EMPTY'
              : label === 'IN' || label === 'NOT IN' || label === 'WAS IN'
                ? `${label} (`
                : label;
        return {
          label,
          insert,
          kind: 'operator' as const,
          detail: OP_DETAIL[o],
        };
      })
      .filter((o) => !prefix || startsWith(o.label, prefix));
  } else if (p.at === 'value') {
    const f = p.field;
    const users = f?.type === 'user' ? cat.users : [];
    if (users.length)
      items = users
        .filter(
          (u) =>
            !prefix || words(u.name, prefix) || startsWith(u.email, prefix),
        )
        .map((u) => ({
          label: u.name,
          insert: quote(u.email),
          kind: 'value' as const,
          detail: u.email,
        }));
    else
      items = (f?.values ?? [])
        .filter((v) => !prefix || words(v, prefix))
        .map((v) => ({ label: v, insert: quote(v), kind: 'value' as const }));
    const kinds = f
      ? functionKinds(f.type)
      : ['user', 'date', 'sprint', 'issue'];
    for (const fn of cat.functions)
      if (kinds.includes(fn.kind) && (!prefix || startsWith(fn.name, prefix)))
        items.push({
          label: fn.signature,
          insert: `${fn.name}()`,
          kind: 'function',
        });
    if (f?.operators.includes('is') && (!prefix || startsWith('EMPTY', prefix)))
      items.push({ label: 'EMPTY', insert: 'EMPTY', kind: 'keyword' });
  } else if (p.at !== 'none') {
    const kws =
      p.at === 'by'
        ? ['BY']
        : p.at === 'direction'
          ? ['ASC', 'DESC']
          : p.history
            ? [
                'AND',
                'OR',
                'FROM',
                'TO',
                'BY',
                'AFTER',
                'BEFORE',
                'ON',
                'DURING',
                'ORDER BY',
              ]
            : ['AND', 'OR', 'ORDER BY'];
    items = kws
      .filter((k) => !prefix || startsWith(k, prefix))
      .map((k) => ({ label: k, insert: k, kind: 'keyword' as const }));
  }
  return { from, to, items: items.slice(0, limit) };
}

/**
 * Replaces `from..to` (character offsets) with `insert`, followed by a space unless a function's
 * parentheses or a list's opening one should take the next keystroke. Returns the text and where
 * the cursor goes.
 */
export function applySuggestion(
  src: string,
  range: { from: number; to: number },
  insert: string,
): { text: string; cursor: number } {
  const chars = Array.from(src);
  const head = chars.slice(0, range.from).join('');
  const tail = chars.slice(range.to).join('');
  const fn = insert.endsWith('()');
  const open = insert.endsWith('(');
  const glue = fn || open || /^[\s),]/.test(tail) ? '' : ' ';
  const text = head + insert + glue + tail;
  const cursor = Array.from(head + insert + glue).length - (fn ? 1 : 0);
  return { text, cursor };
}
