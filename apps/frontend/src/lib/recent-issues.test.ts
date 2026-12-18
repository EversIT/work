import { beforeEach, describe, expect, it } from 'vitest';
import { recentIssues, rememberIssue } from './recent-issues';

const r = (n: number) => ({ key: `A-${n}`, title: `t${n}`, typeId: 'x' });

describe('recent issues', () => {
  beforeEach(() => localStorage.clear());
  it('keeps the newest first and each issue once', () => {
    rememberIssue('w', r(1));
    rememberIssue('w', r(2));
    rememberIssue('w', r(1));
    expect(recentIssues('w').map((x) => x.key)).toEqual(['A-1', 'A-2']);
  });
  it('keeps eight per workspace', () => {
    for (let i = 1; i <= 10; i++) rememberIssue('w', r(i));
    expect(recentIssues('w')).toHaveLength(8);
    expect(recentIssues('w')[0].key).toBe('A-10');
    expect(recentIssues('other')).toEqual([]);
  });
  it('survives broken storage', () => {
    localStorage.setItem('recent-issues:w', '{nope');
    expect(recentIssues('w')).toEqual([]);
  });
});
