import { describe, expect, it } from 'vitest';
import { barShare, scopedQuery, starterWidgets } from './dashboards';

describe('dashboards', () => {
  it('scales bars to the largest and keeps small ones visible', () => {
    expect(barShare(10, 10)).toBe(100);
    expect(barShare(5, 10)).toBe(50);
    expect(barShare(1, 1000)).toBe(3);
    expect(barShare(0, 10)).toBe(0);
    expect(barShare(3, 0)).toBe(0);
  });
  it('starts with valid widgets', () => {
    const w = starterWidgets({
      open: 'a',
      byStatus: 'b',
      byComponent: 'c',
      recent: 'd',
      goals: 'e',
    });
    expect(
      w.filter((x) => x.kind === 'breakdown').every((x) => x.group_by),
    ).toBe(true);
    expect(w).toHaveLength(5);
  });
});

describe('scopedQuery', () => {
  it('limits a query to the project and keeps its order', () => {
    expect(scopedQuery('', 'ACME')).toBe('project = "ACME"');
    expect(scopedQuery('a = 1 OR b = 2 ORDER BY updated DESC', 'ACME')).toBe(
      'project = "ACME" AND (a = 1 OR b = 2) ORDER BY updated DESC',
    );
    expect(scopedQuery('ORDER BY key', 'ACME')).toBe(
      'project = "ACME" ORDER BY key',
    );
  });
  it('reads past quoted words and leaves a chosen project alone', () => {
    expect(scopedQuery('text ~ "order by project"', 'ACME')).toBe(
      'project = "ACME" AND (text ~ "order by project")',
    );
    expect(scopedQuery('project = WEB', 'ACME')).toBe('project = WEB');
  });
});
