import { describe, expect, it } from 'vitest';
import { PRESENCE_COLORS, colorFor, initials, peersOf } from './presence';

describe('presence', () => {
  it('gives one person one colour from the palette', () => {
    const id = '0f8fad5b-d9cb-469f-a165-70867728950e';
    expect(colorFor(id)).toBe(colorFor(id));
    expect(PRESENCE_COLORS).toContain(colorFor(id));
    const colors = new Set(
      Array.from({ length: 40 }, (_, i) => colorFor(`user-${i}`)),
    );
    expect(colors.size).toBeGreaterThan(4);
  });

  it('lists each other person once, without oneself', () => {
    const states = new Map<number, Record<string, unknown>>([
      [1, { user: { id: 'me', name: 'Me' } }],
      [2, { user: { id: 'b', name: 'Ben', color: '#1f845a' } }],
      [3, { user: { id: 'a', name: 'Ada' } }],
      [4, { user: { id: 'b', name: 'Ben' } }], // a second tab
      [5, { cursor: null }], // not announced yet
      [6, { user: { name: 'No id' } }],
    ]);
    expect(peersOf(states, 1)).toEqual([
      { id: 'a', name: 'Ada', color: colorFor('a') },
      { id: 'b', name: 'Ben', color: '#1f845a' },
    ]);
  });

  it('makes initials', () => {
    expect(initials('Ada Lovelace')).toBe('AL');
    expect(initials('  ben ')).toBe('B');
    expect(initials('Jean Paul Sartre')).toBe('JS');
    expect(initials('')).toBe('?');
  });
});
