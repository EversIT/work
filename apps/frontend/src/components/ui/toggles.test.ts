// @vitest-environment node
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const root = fileURLToPath(new URL('..', import.meta.url));

/**
 * In HeroUI only `*.Content` is the clickable label. A `*.Control` outside of it looks like a
 * switch or box but does nothing when clicked.
 */
describe('switches, checkboxes and radios', () => {
  const files = readdirSync(root, { recursive: true, encoding: 'utf8' })
    // The editor's own checkbox is not HeroUI's.
    .filter((f) => f.endsWith('.tsx') && !f.startsWith('editor'));

  it('keep the control inside its clickable label', () => {
    const outside: string[] = [];
    for (const file of files) {
      const source = readFileSync(join(root, file), 'utf8');
      for (const m of source.matchAll(/<(Switch|Checkbox|Radio)\.Control\b/g)) {
        const before = source.slice(0, m.index);
        const open = before.lastIndexOf(`<${m[1]}.Content`);
        if (open < 0 || before.lastIndexOf(`</${m[1]}.Content>`) > open) {
          outside.push(`${file}:${before.split('\n').length}`);
        }
      }
    }
    expect(outside).toEqual([]);
  });
});
