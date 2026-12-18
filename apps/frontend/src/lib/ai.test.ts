import { afterEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../api/fetcher';
import { streamAi } from './ai';

/** A response whose body arrives in the given pieces, as a network delivers it. */
function sse(pieces: string[], status = 200) {
  const enc = new TextEncoder();
  return new Response(
    new ReadableStream({
      start(c) {
        for (const p of pieces) c.enqueue(enc.encode(p));
        c.close();
      },
    }),
    { status, headers: { 'content-type': 'text/event-stream' } },
  );
}

afterEach(() => vi.unstubAllGlobals());

describe('streamAi', () => {
  it('hands over the text as it grows and resolves with the done event', async () => {
    const fetchMock = vi
      .fn<typeof fetch>()
      .mockResolvedValue(
        sse([
          'event: sources\ndata: [{"key":"A-1"}]\n\nevent: delta\ndata: {"text":"Der "}\n\nevent: de',
          'lta\ndata: {"text":"Server"}\n\n: keep-alive\n\n',
          'event: done\ndata: {"text":"Der Server","document":[]}\n\n',
        ]),
      );
    vi.stubGlobal('fetch', fetchMock);
    const seen: string[] = [];
    const events: [string, unknown][] = [];
    const out = await streamAi<{ text: string }>(
      '/ai/text',
      { action: 'improve' },
      {
        onText: (t) => seen.push(t),
        onEvent: (n, d) => events.push([n, d]),
      },
    );
    expect(seen).toEqual(['Der ', 'Der Server']);
    expect(events).toEqual([['sources', [{ key: 'A-1' }]]]);
    expect(out.text).toBe('Der Server');
    const [url, init] = fetchMock.mock.calls[0];
    expect(url).toBe('/api/v1/ai/text');
    expect(init.headers.Accept).toBe('text/event-stream');
  });

  it('turns an error event into an ApiError', async () => {
    vi.stubGlobal(
      'fetch',
      vi
        .fn()
        .mockResolvedValue(
          sse([
            'event: error\ndata: {"error":"the local model could not answer"}\n\n',
          ]),
        ),
    );
    await expect(streamAi('/ai/text', {})).rejects.toMatchObject({
      status: 502,
    });
  });

  it('keeps refusals before the answer as ordinary API errors', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        new Response(JSON.stringify({ error: 'unknown action' }), {
          status: 400,
        }),
      ),
    );
    const err = await streamAi('/ai/text', {}).catch((e) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect(err.status).toBe(400);
    expect(err.body).toEqual({ error: 'unknown action' });
  });

  it('fails when the stream ends without a done event', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(sse(['event: delta\ndata: {"text":"x"}\n\n'])),
    );
    await expect(streamAi('/ai/text', {})).rejects.toMatchObject({
      status: 502,
    });
  });
});
