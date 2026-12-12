import { describe, expect, it } from 'vitest';
import {
  SIDEBAR_DEFAULT,
  SIDEBAR_MAX,
  SIDEBAR_MIN,
  clampWidth,
  parseLayout,
} from './resizable-sidebar';

describe('sidebar layout', () => {
  it('keeps the width within bounds', () => {
    expect(clampWidth(10)).toBe(SIDEBAR_MIN);
    expect(clampWidth(9999)).toBe(SIDEBAR_MAX);
    expect(clampWidth(250.4)).toBe(250);
  });
  it('reads what was stored, and the default for anything else', () => {
    expect(parseLayout('{"width":300,"icons":true}')).toEqual({
      width: 300,
      icons: true,
    });
    expect(parseLayout('nonsense')).toEqual({
      width: SIDEBAR_DEFAULT,
      icons: false,
    });
    expect(parseLayout(null).width).toBe(SIDEBAR_DEFAULT);
  });
});
