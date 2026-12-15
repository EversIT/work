import { ApiError } from '../../api/fetcher';
import { BridgeHostError, type Handlers } from './host';

/** What the bridge host's storage methods need from the API; the generated functions fit. */
export interface StorageApi {
  get(
    id: string,
    input: { key: string; scope: string },
  ): Promise<{ data: unknown }>;
  set(
    id: string,
    input: { key: string; scope: string; value: object; if_version?: number },
  ): Promise<{ data: unknown }>;
  remove(
    id: string,
    input: { key: string; scope: string; if_version?: number },
  ): Promise<{ data: unknown }>;
  list(
    id: string,
    input: {
      scope: string;
      prefix?: string;
      limit?: number;
      cursor?: string;
    },
  ): Promise<{ data: unknown }>;
}

/** An API failure as the bridge says it. The server marks its two 400s that need a name. */
export function bridgeError(e: unknown): BridgeHostError {
  if (e instanceof BridgeHostError) return e;
  if (e instanceof ApiError) {
    const text =
      e.body && typeof e.body === 'object' && 'error' in e.body
        ? String((e.body as { error: unknown }).error)
        : '';
    switch (e.status) {
      case 400:
        if (text.startsWith('quota_exceeded'))
          return new BridgeHostError('quota_exceeded', 'The storage is full');
        if (text.startsWith('too_large'))
          return new BridgeHostError('too_large', 'The value is too large');
        return new BridgeHostError('invalid', 'The request was refused');
      case 401:
      case 403:
        return new BridgeHostError('forbidden', 'This is not allowed');
      case 404:
        return new BridgeHostError('not_found', 'Not found');
      case 409:
        return new BridgeHostError('conflict', 'The stored version differs');
      case 429:
        return new BridgeHostError('rate_limited', 'Too many requests');
    }
  }
  return new BridgeHostError('unavailable', 'work did not answer');
}

const run = async <T>(f: () => Promise<T>): Promise<T> => {
  try {
    return await f();
  } catch (e) {
    throw bridgeError(e);
  }
};

/**
 * The storage methods of the bridge for one installation, on the storage routes. The host has
 * validated the parameters; the server checks everything again.
 */
export function storageHandlers(id: string, api: StorageApi): Handlers {
  return {
    'storage.get': (p) =>
      run(async () => {
        const r = (await api.get(id, p)).data as {
          found: boolean;
          value: unknown;
          version: number;
        };
        return r.found ? { value: r.value, version: r.version } : null;
      }),
    'storage.set': (p) =>
      run(async () => {
        const r = (
          await api.set(id, {
            key: p.key,
            scope: p.scope,
            value: p.value as object,
            if_version: p.ifVersion,
          })
        ).data as { version: number };
        return { version: r.version };
      }),
    'storage.delete': (p) =>
      run(async () => {
        await api.remove(id, {
          key: p.key,
          scope: p.scope,
          if_version: p.ifVersion,
        });
        return {};
      }),
    'storage.list': (p) =>
      run(async () => {
        const r = (await api.list(id, p)).data as {
          keys: string[];
          cursor?: string | null;
        };
        return r.cursor ? { keys: r.keys, cursor: r.cursor } : { keys: r.keys };
      }),
  };
}

/** What `api.request` needs from the API: the one route that makes the call for the person. */
export type ApiCall = (
  id: string,
  input: {
    method: string;
    path: string;
    query?: Record<string, string | number | boolean>;
    body?: unknown;
  },
) => Promise<{ data: unknown }>;

/**
 * `api.request` of the bridge: the call goes through work's own route, which checks the path, the
 * app's scopes and the person's rights. A refusal by work's API arrives as `{status, body}`.
 */
export function apiRequestHandler(id: string, call: ApiCall): Handlers {
  return {
    'api.request': (p) =>
      run(async () => {
        const r = (
          await call(id, {
            method: p.method,
            path: p.path,
            query: Object.keys(p.query).length > 0 ? p.query : undefined,
            body: p.body,
          })
        ).data as { status: number; body: unknown };
        return { status: r.status, body: r.body };
      }),
  };
}

/**
 * `app.call` of the bridge: work asks the app's own server, signed, on behalf of the person. What
 * the server answers, error statuses included, comes back as `{status, body}`.
 */
export function appCallHandler(id: string, call: ApiCall): Handlers {
  return {
    'app.call': (p) =>
      run(async () => {
        const r = (
          await call(id, {
            method: p.method,
            path: p.path,
            query: Object.keys(p.query).length > 0 ? p.query : undefined,
            body: p.body,
          })
        ).data as { status: number; body: unknown };
        return { status: r.status, body: r.body };
      }),
  };
}
