import { afterEach, describe, expect, it, vi } from 'vitest';
import { hasAccessToken, refreshSession, setAccessToken } from './fetcher';

const answer = (status: number, body: unknown = {}) =>
  vi.fn<() => Promise<Response>>(
    async () => new Response(JSON.stringify(body), { status }),
  );

describe('refreshSession', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    setAccessToken(null);
  });

  it('signs in with a new token', async () => {
    vi.stubGlobal('fetch', answer(200, { access_token: 'fresh' }));
    expect(await refreshSession()).toBe('ok');
    expect(hasAccessToken()).toBe(true);
  });

  it('retries once when another tab rotated the cookie a moment ago', async () => {
    const fetch = vi
      .fn<() => Promise<Response>>()
      .mockResolvedValueOnce(new Response('{}', { status: 409 }))
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ access_token: 'fresh' }), {
          status: 200,
        }),
      );
    vi.stubGlobal('fetch', fetch);
    expect(await refreshSession()).toBe('ok');
    expect(fetch).toHaveBeenCalledTimes(2);
  });

  it('is signed out only when the server refuses the session', async () => {
    setAccessToken('old');
    vi.stubGlobal('fetch', answer(401));
    expect(await refreshSession()).toBe('signed-out');
    expect(hasAccessToken()).toBe(false);
  });

  it('treats an outage as unavailable, not as a sign-out', async () => {
    for (const fetch of [
      answer(502),
      answer(503),
      vi.fn<() => Promise<Response>>(async () => {
        throw new TypeError('network down');
      }),
    ]) {
      vi.stubGlobal('fetch', fetch);
      expect(await refreshSession()).toBe('unavailable');
    }
  });
});
