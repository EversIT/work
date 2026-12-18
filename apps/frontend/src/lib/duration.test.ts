import { describe, expect, it } from 'vitest';
import { formatDuration, parseDuration } from './duration';

describe('duration', () => {
  it('reads working time as people write it', () => {
    expect(parseDuration('2h 30m')).toBe(150);
    expect(parseDuration('1d')).toBe(480);
    expect(parseDuration('1w 1d')).toBe(2880);
    expect(parseDuration('90')).toBe(90);
    expect(parseDuration('1,5h')).toBe(90);
    expect(parseDuration('soon')).toBeNull();
    expect(parseDuration('')).toBeNull();
  });
  it('writes it back', () => {
    expect(formatDuration(150)).toBe('2h 30m');
    expect(formatDuration(480)).toBe('1d');
    expect(formatDuration(0)).toBe('0m');
    expect(formatDuration(parseDuration('1w 2d 3h 4m') ?? 0)).toBe(
      '1w 2d 3h 4m',
    );
  });
});
