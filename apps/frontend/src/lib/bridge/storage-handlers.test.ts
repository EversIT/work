import { describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../api/fetcher';
import { BridgeHostError } from './host';
import {
  apiRequestHandler,
  appCallHandler,
  bridgeError,
  storageHandlers,
  type ApiCall,
  type StorageApi,
} from './storage-handlers';

type Any = Promise<{ data: unknown }>;
const api = (over: Partial<StorageApi> = {}): StorageApi => ({
  get: vi.fn<StorageApi['get']>(),
  set: vi.fn<StorageApi['set']>(),
  remove: vi.fn<StorageApi['remove']>(),
  list: vi.fn<StorageApi['list']>(),
  ...over,
});
const ok = (data: unknown): Any => Promise.resolve({ data });

describe('storage handlers', () => {
  it('reads: a missing key is null', async () => {
    const h = storageHandlers(
      'i1',
      api({
        get: vi
          .fn<StorageApi['get']>()
          .mockReturnValueOnce(ok({ found: true, value: 'Hi', version: 3 }))
          .mockReturnValueOnce(ok({ found: false, value: null, version: 0 })),
      }),
    );
    const p = { key: 'a', scope: 'user' as const };
    expect(await h['storage.get']!(p)).toEqual({ value: 'Hi', version: 3 });
    expect(await h['storage.get']!(p)).toBeNull();
  });
  it('writes with the version the page named', async () => {
    const set = vi.fn<StorageApi['set']>().mockReturnValue(ok({ version: 2 }));
    const h = storageHandlers('i1', api({ set }));
    expect(
      await h['storage.set']!({
        key: 'a',
        scope: 'app',
        value: { n: 1 },
        ifVersion: 1,
      }),
    ).toEqual({ version: 2 });
    expect(set).toHaveBeenCalledWith('i1', {
      key: 'a',
      scope: 'app',
      value: { n: 1 },
      if_version: 1,
    });
  });
  it('deletes and lists', async () => {
    const remove = vi
      .fn<StorageApi['remove']>()
      .mockReturnValue(ok({ ok: true }));
    const list = vi
      .fn<StorageApi['list']>()
      .mockReturnValueOnce(ok({ keys: ['a'], cursor: 'a' }))
      .mockReturnValueOnce(ok({ keys: ['b'], cursor: null }));
    const h = storageHandlers('i1', api({ remove, list }));
    expect(await h['storage.delete']!({ key: 'a', scope: 'user' })).toEqual({});
    const q = { scope: 'user' as const, limit: 10 };
    expect(await h['storage.list']!(q)).toEqual({ keys: ['a'], cursor: 'a' });
    expect(await h['storage.list']!(q)).toEqual({ keys: ['b'] });
  });
  it('turns API failures into bridge errors', async () => {
    const get = vi
      .fn<StorageApi['get']>()
      .mockRejectedValue(new ApiError(409, { error: 'conflict' }));
    const h = storageHandlers('i1', api({ get }));
    await expect(
      h['storage.get']!({ key: 'a', scope: 'user' }),
    ).rejects.toMatchObject({ code: 'conflict' });
  });
});

describe('bridgeError', () => {
  const code = (status: number, error = '') =>
    bridgeError(new ApiError(status, { error })).code;
  it('names what the server marked', () => {
    expect(code(400, 'quota_exceeded: the app’s storage is full')).toBe(
      'quota_exceeded',
    );
    expect(code(400, 'too_large: a value is at most 64 KiB')).toBe('too_large');
    expect(code(400, 'key must be 1 to 128')).toBe('invalid');
  });
  it('maps the statuses', () => {
    expect(code(401)).toBe('forbidden');
    expect(code(403)).toBe('forbidden');
    expect(code(404)).toBe('not_found');
    expect(code(409)).toBe('conflict');
    expect(code(429)).toBe('rate_limited');
    expect(code(500)).toBe('unavailable');
  });
  it('says nothing of what is behind it', () => {
    const e = bridgeError(
      new ApiError(400, { error: 'SELECT * FROM secrets' }),
    );
    expect(e.message).not.toContain('SELECT');
    expect(bridgeError(new Error('boom: password=x')).code).toBe('unavailable');
    expect(bridgeError(new Error('boom: password=x')).message).not.toContain(
      'password',
    );
  });
  it('keeps a bridge error as it is', () => {
    const e = new BridgeHostError('conflict', 'x');
    expect(bridgeError(e)).toBe(e);
  });
});

describe('api.request handler', () => {
  it('sends the call and returns status and body', async () => {
    const call = vi
      .fn<ApiCall>()
      .mockReturnValue(ok({ status: 200, body: { key: 'W-1' } }));
    const h = apiRequestHandler('i1', call);
    const r = await h['api.request']!(
      { method: 'GET', path: '/issues/W-1', query: {} },
      new Set(),
    );
    expect(r).toEqual({ status: 200, body: { key: 'W-1' } });
    expect(call).toHaveBeenCalledWith('i1', {
      method: 'GET',
      path: '/issues/W-1',
      query: undefined,
      body: undefined,
    });
  });

  it('turns a refusal into a bridge error', async () => {
    const h = apiRequestHandler(
      'i1',
      vi.fn<ApiCall>().mockRejectedValue(new ApiError(403, {})),
    );
    await expect(
      h['api.request']!({ method: 'GET', path: '/x', query: {} }, new Set()),
    ).rejects.toMatchObject({ code: 'forbidden' });
  });
});

describe('app.call handler', () => {
  it('asks the app and returns what it answered, errors included', async () => {
    const call = vi
      .fn<ApiCall>()
      .mockReturnValue(ok({ status: 500, body: 'no' }));
    const h = appCallHandler('i1', call);
    const r = await h['app.call']!({
      method: 'POST',
      path: '/report',
      query: { week: 3 },
      body: { a: 1 },
    });
    expect(r).toEqual({ status: 500, body: 'no' });
    expect(call).toHaveBeenCalledWith('i1', {
      method: 'POST',
      path: '/report',
      query: { week: 3 },
      body: { a: 1 },
    });
  });

  it('turns a refusal into a bridge error', async () => {
    const h = appCallHandler(
      'i1',
      vi.fn<ApiCall>().mockRejectedValue(new ApiError(404, {})),
    );
    await expect(
      h['app.call']!({ method: 'GET', path: '/x', query: {} }),
    ).rejects.toMatchObject({ code: 'not_found' });
  });
});
