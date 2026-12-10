import { describe, expect, it } from 'vitest';
import {
  anchorText,
  findAnchor,
  occurrenceAt,
  offsetOf,
  rangeAt,
} from './text-anchors';

describe('findAnchor / occurrenceAt', () => {
  const text = 'Ship it on Monday, not on Monday night';
  it('finds the chosen match, and the same one back', () => {
    expect(findAnchor(text, 'Monday', 0)).toBe(11);
    expect(findAnchor(text, 'Monday', 1)).toBe(26);
    expect(occurrenceAt(text, 'Monday', 26)).toBe(1);
    expect(occurrenceAt(text, 'Monday', 11)).toBe(0);
  });
  it('falls back to the last match, or none', () => {
    expect(findAnchor(text, 'Monday', 5)).toBe(26);
    expect(findAnchor(text, 'Friday', 0)).toBe(-1);
    expect(findAnchor(text, '', 0)).toBe(-1);
  });
  it('counts overlapping matches', () => {
    expect(findAnchor('aaaa', 'aa', 1)).toBe(1);
    expect(occurrenceAt('aaaa', 'aa', 2)).toBe(2);
  });
});

describe('DOM offsets', () => {
  const root = () => {
    const div = document.createElement('div');
    div.innerHTML = '<p>Hello <strong>bold</strong> world</p><p>Next</p>';
    document.body.append(div);
    return div;
  };
  it('reads the text over elements and maps offsets both ways', () => {
    const r = root();
    expect(anchorText(r)).toBe('Hello bold worldNext');
    const strong = r.querySelector('strong')!.firstChild!;
    expect(offsetOf(r, strong, 2)).toBe(8);
    const range = rangeAt(r, 6, 16)!;
    expect(range.toString()).toBe('bold world');
    expect(rangeAt(r, 16, 20)!.toString()).toBe('Next');
    expect(rangeAt(r, 18, 99)).toBeNull();
  });
});
