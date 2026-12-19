import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { demoAnswers } from './server';

/**
 * The demo has to show everything: every read the app can make needs an answer there. A new
 * endpoint fails this test until it gets one in `src/demo`, or a reason below why it cannot.
 */
const CANNOT: [RegExp, string][] = [
  [/\/events$/, 'live update stream, the demo has no second person'],
  [
    /\/(files|media|logos|shape-libraries)\/|\/favicon$/,
    'a file the browser loads by its address',
  ],
  [/^\/auth\/(saml|sso|extensions)\//, 'redirects to an identity provider'],
];

const GENERATED = join(__dirname, '../api/generated');

/** Every GET of the generated client, with `1` in the place of ids. */
function reads(): string[] {
  const found = new Set<string>();
  for (const dir of readdirSync(GENERATED, { withFileTypes: true })) {
    if (!dir.isDirectory() || dir.name === 'model') continue;
    const code = readFileSync(
      join(GENERATED, dir.name, `${dir.name}.ts`),
      'utf8',
    );
    const urls = new Map<string, string>();
    for (const [, name, body] of code.matchAll(
      /export const (get\w+Url) =([\s\S]*?)\r?\n}/g,
    )) {
      const last = [...body.matchAll(/`\/api\/v1((?:\$\{[^}]*\}|[^`?$])*)/g)];
      const path = last.at(-1)?.[1];
      if (path) urls.set(name, path.replace(/\$\{[^}]*\}/g, '1'));
    }
    for (const [, name] of code.matchAll(
      /(get\w+Url)\([^)]*\),\s*\{[^}]*?method: 'GET'/g,
    )) {
      const path = urls.get(name);
      if (path) found.add(path);
    }
  }
  return [...found].sort();
}

describe('demo', () => {
  it('finds the reads of the client', () => {
    expect(reads().length).toBeGreaterThan(100);
  });

  it('answers every one of them', () => {
    const missing = reads().filter(
      (path) =>
        !demoAnswers('GET', path) && !CANNOT.some(([re]) => re.test(path)),
    );
    expect(missing).toEqual([]);
  });
});
