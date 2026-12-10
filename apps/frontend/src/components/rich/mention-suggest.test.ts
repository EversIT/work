import { describe, expect, it } from 'vitest';
import { matchPeople, mentionedIds } from './mention-suggest';

const people = [
  { id: '1', label: 'Ada Lovelace' },
  { id: '2', label: 'Alan Turing' },
  { id: '3', label: 'Grace Hopper' },
  { id: '4', label: 'Katherine Johnson' },
];

describe('matchPeople', () => {
  it('prefers names that start with what was typed', () => {
    expect(matchPeople(people, 'a').map((p) => p.id)).toEqual([
      '1',
      '2',
      '3',
      '4',
    ]);
    expect(matchPeople(people, 'ho').map((p) => p.id)).toEqual(['3']);
    expect(matchPeople(people, 'ohn').map((p) => p.id)).toEqual(['4']); // inside a name
    expect(matchPeople(people, 'TUR').map((p) => p.id)).toEqual(['2']);
    expect(matchPeople(people, 'xyz')).toEqual([]);
  });

  it('offers at most eight people', () => {
    const many = Array.from({ length: 20 }, (_, i) => ({
      id: String(i),
      label: `Person ${i}`,
    }));
    expect(matchPeople(many, '')).toHaveLength(8);
  });
});

describe('mentionedIds', () => {
  it('finds every person mentioned, each once', () => {
    const doc = {
      type: 'doc',
      content: [
        {
          type: 'paragraph',
          content: [
            { type: 'mention', attrs: { id: 'a', label: 'Ada' } },
            { type: 'text', text: ' and ' },
            { type: 'mention', attrs: { id: 'b', label: 'Ben' } },
          ],
        },
        {
          type: 'bulletList',
          content: [
            {
              type: 'listItem',
              content: [
                {
                  type: 'paragraph',
                  content: [{ type: 'mention', attrs: { id: 'a' } }],
                },
              ],
            },
          ],
        },
      ],
    };
    expect(mentionedIds(doc)).toEqual(['a', 'b']);
    expect(mentionedIds(null)).toEqual([]);
  });
});
