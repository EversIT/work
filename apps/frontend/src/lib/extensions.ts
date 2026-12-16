/**
 * Helpers for apps (extensions). Texts of an app come in two shapes: a string, or an object of
 * language tag to string with at least `en` (`{ "en": "...", "de": "..." }`).
 */

/** The text in the reader's language, else English, else the first one there is. */
export function pickText(text: unknown, locale: string): string {
  if (typeof text === 'string') return text;
  if (text && typeof text === 'object') {
    const m = text as Record<string, unknown>;
    const pick = (k: string) =>
      typeof m[k] === 'string' ? (m[k] as string) : '';
    return (
      pick(locale) ||
      pick(locale.slice(0, 2)) ||
      pick('en') ||
      Object.values(m).find((v): v is string => typeof v === 'string') ||
      ''
    );
  }
  return '';
}

/** `read:issue` is `read_issue` in the message files: a colon would read as part of a key path. */
export const scopeKey = (scope: string) => scope.replace(/[^a-z]/g, '_');

/** A scope that lets the app change something or reach outside work (shown with more weight). */
export function isSensitiveScope(scope: string): boolean {
  return (
    scope.startsWith('write:') ||
    scope === 'network:egress' ||
    scope === 'network:inbound' ||
    scope === 'identity:service'
  );
}

/** 1536 -> "1.5 KB". */
export function packageSize(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(n < 10 * 1024 ? 1 : 0)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

export type TextBlock = { kind: 'list' | 'paragraph'; lines: string[] };

/**
 * The longer description of an app as blocks: paragraphs (split by a blank line), and a block whose every
 * line starts with "- " as a list. Nothing else is recognised, so the text is never read as markup.
 */
export function textBlocks(text: string): TextBlock[] {
  return text
    .split(/\n{2,}/)
    .map((b) => b.split('\n').filter((l) => l.trim() !== ''))
    .filter((lines) => lines.length > 0)
    .map((lines) =>
      lines.every((l) => l.startsWith('- '))
        ? { kind: 'list', lines: lines.map((l) => l.slice(2)) }
        : { kind: 'paragraph', lines },
    );
}
