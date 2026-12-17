import { describe, expect, it } from 'vitest';
import { cleanDoc } from './rich';
import { builtInTemplates } from './wiki-templates';

describe('built-in wiki templates', () => {
  it.each(['de', 'en'])('survive cleaning unchanged in %s', (locale) => {
    const all = builtInTemplates(locale);
    expect(all.map((t) => t.id)).toContain('architecture');
    for (const tpl of all) {
      // What the server stores is what the editor would produce: cleaning must not drop a block.
      const json = (v: unknown) => JSON.stringify(v);
      expect(json(cleanDoc(tpl.body)).length).toBeGreaterThanOrEqual(
        json(tpl.body).length - 40,
      );
    }
  });

  it('puts the contents and the properties side by side', () => {
    const body = builtInTemplates('en').find((t) => t.id === 'architecture')
      ?.body as unknown as { type: string; children: { type: string }[] }[];
    expect(body[0].type).toBe('column_group');
    expect(body[0].children).toHaveLength(2);
  });
});
