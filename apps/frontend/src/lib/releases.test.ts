import { describe, expect, it } from 'vitest';
import type { ReleaseOut } from '../api/generated/model';
import {
  dayNumber,
  releaseNotes,
  releaseProgress,
  releaseState,
  timeline,
} from './releases';

const r = (over: Partial<ReleaseOut>): ReleaseOut => ({
  id: 'r',
  workspace_id: 'w',
  name: '1.0',
  description: '',
  created_at: '2026-12-01T00:00:00Z',
  issue_count: 4,
  done_count: 1,
  ...over,
});
const TODAY = dayNumber('2026-12-15');

describe('releaseState', () => {
  it('knows a shipped release first', () => {
    expect(
      releaseState(
        r({ released_at: '2026-12-01T00:00:00Z', due_on: '2026-12-01' }),
        TODAY,
      ),
    ).toBe('shipped');
  });
  it('is overdue after its due date, until it ships', () => {
    expect(releaseState(r({ due_on: '2026-12-14' }), TODAY)).toBe('overdue');
    expect(releaseState(r({ due_on: '2026-12-15' }), TODAY)).not.toBe(
      'overdue',
    );
  });
  it('is ready when everything in it is done', () => {
    expect(
      releaseState(
        r({ issue_count: 3, done_count: 3, due_on: '2026-12-30' }),
        TODAY,
      ),
    ).toBe('ready');
    expect(releaseState(r({ issue_count: 0, done_count: 0 }), TODAY)).toBe(
      'planned',
    );
  });
  it('is active once started, planned before', () => {
    expect(releaseState(r({ starts_on: '2026-12-10' }), TODAY)).toBe('active');
    expect(releaseState(r({ starts_on: '2026-12-20' }), TODAY)).toBe('planned');
  });
});

describe('releaseProgress', () => {
  it('is the share of done issues', () => {
    expect(releaseProgress(r({ issue_count: 4, done_count: 1 }))).toBe(25);
    expect(releaseProgress(r({ issue_count: 0, done_count: 0 }))).toBe(0);
  });
});

describe('timeline', () => {
  it('is empty without any due date', () => {
    expect(timeline([r({})], TODAY)).toBeNull();
  });
  it('places bars on one axis that contains today', () => {
    const t = timeline(
      [
        r({ id: 'a', starts_on: '2026-12-01', due_on: '2026-12-20' }),
        r({ id: 'b', starts_on: '2026-12-20', due_on: '2027-01-10' }),
      ],
      TODAY,
    )!;
    const [a, b] = t.bars;
    expect(a.left).toBeLessThan(b.left);
    expect(a.left + a.width).toBeLessThanOrEqual(b.left + 0.001);
    expect(t.today).toBeGreaterThan(a.left);
    expect(t.today).toBeLessThan(a.left + a.width);
    expect(b.left + b.width).toBeLessThanOrEqual(100);
  });
  it('gives a release without a start a month before it is due', () => {
    const t = timeline([r({ due_on: '2026-12-31' })], TODAY)!;
    expect(t.bars[0].width).toBeGreaterThan(0);
  });
});

describe('releaseNotes', () => {
  const labels = { notes: 'Nothing finished yet.', unfinished: 'Not finished' };
  it('groups the finished issues by type and lists the rest', () => {
    const text = releaseNotes(
      '1.0',
      [
        { key: 'A-2', title: 'Fix login', type: 'Bug' },
        { key: 'A-1', title: 'Search', type: 'Story' },
        { key: 'A-3', title: 'Crash', type: 'Bug' },
      ],
      [{ key: 'A-4', title: 'Export', type: 'Story' }],
      labels,
    );
    expect(text).toBe(
      '# 1.0\n\n## Bug\n- Fix login (A-2)\n- Crash (A-3)\n\n## Story\n- Search (A-1)\n\n## Not finished\n- Export (A-4)\n',
    );
  });
  it('says so when nothing is finished', () => {
    expect(releaseNotes('1.0', [], [], labels)).toContain(
      'Nothing finished yet.',
    );
  });
});
