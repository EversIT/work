import { describe, expect, it } from 'vitest';
import { hostOf } from './shortcuts';

describe('hostOf', () => {
  it('shows the host with its port', () => {
    expect(hostOf('https://ci.example.com/job/1?x=2')).toBe('ci.example.com');
    expect(hostOf('http://localhost:3000/a')).toBe('localhost:3000');
  });
  it('falls back to the text', () => {
    expect(hostOf('not a url')).toBe('not a url');
  });
});
