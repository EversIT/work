import { beforeEach, describe, expect, it } from 'vitest';
import { readDraft, writeDraft } from './drafts';

beforeEach(() => window.localStorage.clear());

describe('drafts', () => {
  it('keeps a draft until it is forgotten', () => {
    writeDraft('a', { text: 'half a thought' });
    expect(readDraft('a')).toEqual({ text: 'half a thought' });
    expect(readDraft('b')).toBeNull();
    writeDraft('a', null);
    expect(readDraft('a')).toBeNull();
  });

  it('takes a broken entry for no draft', () => {
    window.localStorage.setItem('work.draft.a', '{');
    expect(readDraft('a')).toBeNull();
  });
});
