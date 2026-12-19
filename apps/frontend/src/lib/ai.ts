import { useGetAiStatus } from '../api/generated/ai/ai';
import { ApiError, currentAccessToken, refreshSession } from '../api/fetcher';
import { isDemo } from '../demo';
import { body } from './api';

/**
 * The AI status while the AI features are on, `undefined` while they are off or not yet known.
 * They are on exactly when an admin has set a self-hosted language model (Administration → AI) or
 * the server has one in its environment; every AI control in the app renders nothing without it.
 */
export function useAiStatus() {
  const status = body(useGetAiStatus({ query: { staleTime: 60_000 } }).data);
  return status?.enabled ? status : undefined;
}

/**
 * Calls an AI endpoint that answers as it writes (`Accept: text/event-stream`): `onText` gets the
 * whole text so far with every new piece, `onEvent` the other events (for example the `sources` of an
 * answer), and the promise resolves with the final answer of the `done` event, the same JSON the
 * endpoint returns without the header. Errors before the answer starts (rights, limits, bad input)
 * are the usual `ApiError`s. Aborting stops the request, and with it the model.
 *
 * Orval cannot stream, so this is the one hand-written client in the AI features.
 */
export async function streamAi<T>(
  path: string,
  payload: unknown,
  options: {
    onText?: (text: string) => void;
    onEvent?: (name: string, data: unknown) => void;
    signal?: AbortSignal;
  } = {},
): Promise<T> {
  const { onText, onEvent, signal } = options;
  const json = JSON.stringify(payload);

  if (isDemo()) return demoStream<T>(path, json, options);

  const call = () =>
    fetch(`/api/v1${path}`, {
      method: 'POST',
      credentials: 'same-origin',
      signal,
      headers: {
        'Content-Type': 'application/json',
        Accept: 'text/event-stream',
        ...(currentAccessToken()
          ? { Authorization: `Bearer ${currentAccessToken()}` }
          : {}),
      },
      body: json,
    });
  let res = await call();
  if (res.status === 401 && (await refreshSession()) === 'ok')
    res = await call();
  if (!res.ok) {
    throw new ApiError(res.status, await res.json().catch(() => undefined));
  }
  if (!res.body) throw new ApiError(502, undefined);

  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';
  let text = '';
  let result: T | undefined;
  const frame = (raw: string) => {
    let name = 'message';
    const data: string[] = [];
    for (const line of raw.split('\n')) {
      if (line.startsWith('event:')) name = line.slice(6).trim();
      else if (line.startsWith('data:')) data.push(line.slice(5).trimStart());
    }
    if (!data.length) return; // a keep-alive comment
    let value: unknown;
    try {
      value = JSON.parse(data.join('\n'));
    } catch {
      return;
    }
    if (name === 'delta') {
      text += String((value as { text?: unknown }).text ?? '');
      onText?.(text);
    } else if (name === 'done') {
      result = value as T;
    } else if (name === 'error') {
      throw new ApiError(502, value);
    } else {
      onEvent?.(name, value);
    }
  };
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true }).replace(/\r\n/g, '\n');
    let end: number;
    while ((end = buffer.indexOf('\n\n')) >= 0) {
      frame(buffer.slice(0, end));
      buffer = buffer.slice(end + 2);
    }
  }
  if (result === undefined) throw new ApiError(502, undefined);
  return result;
}

/** The demo has no model: its made-up answer is written out word by word, like a real one. */
async function demoStream<T>(
  path: string,
  json: string,
  { onText, onEvent, signal }: Parameters<typeof streamAi>[2] & object,
): Promise<T> {
  const { demoRequest } = await import('../demo/server');
  const r = await demoRequest(`/api/v1${path}`, {
    method: 'POST',
    body: json,
  });
  if (r.status >= 400) throw new ApiError(r.status, r.data);
  const data = structuredClone(r.data) as {
    text?: string;
    sources?: unknown;
  };
  if (data.sources) onEvent?.('sources', data.sources);
  // A rule from a sentence arrives piece by piece: the trigger, then every step.
  const rule = data as unknown as {
    name?: string;
    trigger_type?: string;
    trigger_config?: unknown;
    steps?: unknown[];
  };
  if (rule.trigger_type) {
    await new Promise((resolve) => setTimeout(resolve, 400));
    onEvent?.('trigger', {
      type: rule.trigger_type,
      config: rule.trigger_config,
      name: rule.name,
    });
    for (const [index, step] of (rule.steps ?? []).entries()) {
      await new Promise((resolve) => setTimeout(resolve, 500));
      if (signal?.aborted) throw new DOMException('Aborted', 'AbortError');
      onEvent?.('step', { index, step });
    }
  }
  let text = '';
  for (const piece of (data.text ?? '').split(/(?<=\s)/)) {
    await new Promise((resolve) => setTimeout(resolve, 35));
    if (signal?.aborted) throw new DOMException('Aborted', 'AbortError');
    text += piece;
    onText?.(text);
  }
  return data as T;
}
