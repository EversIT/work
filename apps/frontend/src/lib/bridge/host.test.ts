import { describe, expect, it, vi } from 'vitest';
import {
  BridgeHostError,
  LIMITS,
  createBridgeHost,
  jsonBytes,
  visibleContext,
  type HostContext,
  type HostOptions,
  type PortLike,
} from './host';

/** Two ends of a channel in memory; a message arrives on a later tick, as with a real port. */
function pair() {
  const mk = (): PortLike & { peer?: PortLike; closed: boolean } => ({
    onmessage: null,
    closed: false,
    postMessage(data) {
      const peer = this.peer;
      const copy = structuredClone(data);
      queueMicrotask(() => peer?.onmessage?.({ data: copy }));
    },
    close() {
      this.closed = true;
    },
  });
  const host = mk();
  const page = mk();
  host.peer = page;
  page.peer = host;
  return { host, page };
}

const context: HostContext = {
  app: {
    id: 'com.example.hello-panel',
    version: '1.0.0',
    installationId: 'i1',
  },
  placement: { type: 'issuePanel', id: 'hello' },
  locale: 'de',
  theme: { mode: 'dark', accent: '#6e5dc6' },
  user: { id: 'u1', displayName: 'Ada', email: 'ada@example.test' },
  issue: { id: 'x1', key: 'WORK-12', title: 'Secret title' },
  project: { id: 'p1', key: 'WORK', name: 'Work' },
};

function setup(over: Partial<HostOptions> = {}, scopes = ['ui:contribute']) {
  const ui = {
    resize: vi.fn<(...a: unknown[]) => void>(),
    toast: vi.fn<(...a: unknown[]) => void>(),
    navigate: vi.fn<(...a: unknown[]) => void>(),
    close: vi.fn<(...a: unknown[]) => void>(),
  };
  const onEnd = vi.fn<(...a: unknown[]) => void>();
  const onReady = vi.fn<(...a: unknown[]) => void>();
  const host = createBridgeHost({
    scopes,
    context: () => context,
    ui,
    onEnd,
    onReady,
    ...over,
  });
  const { host: hp, page } = pair();
  const conn = host.connect(hp);
  const inbox: Record<string, unknown>[] = [];
  page.onmessage = (e) => inbox.push(e.data as Record<string, unknown>);
  const send = (m: unknown) => page.postMessage(m);
  const tick = () => new Promise((r) => setTimeout(r, 0));
  const ask = async (id: number, method: string, params?: unknown) => {
    send({ id, method, params });
    await tick();
    return inbox.find((m) => m.id === id) as {
      result?: unknown;
      error?: { code: string; message: string };
    };
  };
  return { host, conn, ui, onEnd, onReady, send, ask, inbox, tick, hp };
}

describe('context', () => {
  it('shows only the base fields without the read scopes', () => {
    const v = visibleContext(context, new Set(['ui:contribute']));
    expect(v.user).toEqual({ id: 'u1', displayName: 'Ada' });
    expect(v.issue).toEqual({ id: 'x1', key: 'WORK-12' });
    expect(v.project).toEqual({ id: 'p1', key: 'WORK' });
  });
  it('adds the details with the scopes', () => {
    const v = visibleContext(
      context,
      new Set(['read:user', 'read:issue', 'read:project']),
    );
    expect((v.user as { email: string }).email).toBe('ada@example.test');
    expect((v.issue as { title: string }).title).toBe('Secret title');
    expect((v.project as { name: string }).name).toBe('Work');
  });
  it('is answered by context.get', async () => {
    const t = setup();
    const r = await t.ask(1, 'context.get');
    expect((r.result as { protocol: number }).protocol).toBe(1);
    expect(JSON.stringify(r.result)).not.toContain('Secret title');
  });
});

describe('requests', () => {
  it('refuses a method it does not know', async () => {
    const t = setup();
    expect((await t.ask(1, 'nope')).error?.code).toBe('unsupported');
    expect((await t.ask(2, '__proto__')).error?.code).toBe('unsupported');
    expect((await t.ask(3, 'constructor')).error?.code).toBe('unsupported');
  });
  it('refuses a method whose scope is not granted', async () => {
    const t = setup({}, []);
    expect((await t.ask(1, 'context.get')).error?.code).toBe('forbidden');
    expect(t.ui.toast).not.toHaveBeenCalled();
  });
  it('offers storage only with a handler, and then only with the scope', async () => {
    const without = setup();
    expect(without.host.capabilities).not.toContain('storage.get');
    expect(
      (await without.ask(1, 'storage.get', { key: 'a', scope: 'user' })).error
        ?.code,
    ).toBe('unsupported');

    const get = vi
      .fn<(...a: unknown[]) => Promise<unknown>>()
      .mockResolvedValue({ value: 'Hi', version: 3 });
    const noScope = setup({ handlers: { 'storage.get': get } });
    expect(
      (await noScope.ask(1, 'storage.get', { key: 'a', scope: 'user' })).error
        ?.code,
    ).toBe('forbidden');
    expect(get).not.toHaveBeenCalled();

    const ok = setup({ handlers: { 'storage.get': get } }, [
      'ui:contribute',
      'storage:own',
    ]);
    expect(ok.host.capabilities).toContain('storage.get');
    expect(
      (await ok.ask(1, 'storage.get', { key: 'greeting', scope: 'user' }))
        .result,
    ).toEqual({ value: 'Hi', version: 3 });
    expect(get).toHaveBeenCalledWith({ key: 'greeting', scope: 'user' });
  });
  it('validates storage parameters before the handler sees them', async () => {
    const set = vi
      .fn<(...a: unknown[]) => Promise<unknown>>()
      .mockResolvedValue({ version: 1 });
    const t = setup({ handlers: { 'storage.set': set } }, [
      'ui:contribute',
      'storage:own',
    ]);
    for (const [i, p] of [
      { key: '', scope: 'user', value: 1 },
      { key: 'a b', scope: 'user', value: 1 },
      { key: 'a', scope: 'everyone', value: 1 },
      { key: 'a', scope: 'user' },
      { key: 'a', scope: 'user', value: 1, ifVersion: -1 },
    ].entries())
      expect((await t.ask(i + 1, 'storage.set', p)).error?.code).toBe(
        'invalid',
      );
    const big = await t.ask(9, 'storage.set', {
      key: 'a',
      scope: 'app',
      value: 'x'.repeat(LIMITS.storageValueBytes),
    });
    expect(big.error?.code).toBe('too_large');
    expect(set).not.toHaveBeenCalled();
    expect(
      (
        await t.ask(10, 'storage.set', {
          key: 'a',
          scope: 'app',
          value: { n: 1 },
        })
      ).result,
    ).toEqual({ version: 1 });
  });
  it('passes the error code of a handler on, and hides other errors', async () => {
    const get = vi
      .fn<(...a: unknown[]) => Promise<unknown>>()
      .mockRejectedValueOnce(
        new BridgeHostError('conflict', 'someone wrote first'),
      )
      .mockRejectedValueOnce(new Error('password=hunter2 in stack trace'));
    const t = setup({ handlers: { 'storage.get': get } }, [
      'ui:contribute',
      'storage:own',
    ]);
    const a = await t.ask(1, 'storage.get', { key: 'a', scope: 'user' });
    expect(a.error).toEqual({
      code: 'conflict',
      message: 'someone wrote first',
    });
    const b = await t.ask(2, 'storage.get', { key: 'a', scope: 'user' });
    expect(b.error?.code).toBe('internal');
    expect(JSON.stringify(b)).not.toContain('hunter2');
  });
  it('checks the paths of api.request and app.call', async () => {
    const call = vi
      .fn<(...a: unknown[]) => Promise<unknown>>()
      .mockResolvedValue({ status: 200, body: {} });
    const t = setup({ handlers: { 'api.request': call, 'app.call': call } });
    for (const [i, path] of [
      '/../admin/users',
      '/issues/../../admin',
      'https://evil.example/x',
      '//evil.example/x',
      '/issues?x=1',
      '/%2e%2e/admin',
      '/a\\b',
      'issues/1',
    ].entries()) {
      expect(
        (await t.ask(i + 1, 'api.request', { method: 'GET', path })).error
          ?.code,
      ).toBe('invalid');
      expect(
        (await t.ask(i + 50, 'app.call', { method: 'GET', path })).error?.code,
      ).toBe('invalid');
    }
    expect(call).not.toHaveBeenCalled();
    const r = await t.ask(99, 'api.request', {
      method: 'GET',
      path: '/issues/WORK-12',
      query: { expand: 'fields' },
    });
    expect(r.result).toEqual({ status: 200, body: {} });
    expect(call).toHaveBeenCalledWith(
      {
        method: 'GET',
        path: '/issues/WORK-12',
        query: { expand: 'fields' },
        body: undefined,
      },
      new Set(['ui:contribute']),
    );
    expect(
      (await t.ask(100, 'api.request', { method: 'TRACE', path: '/x' })).error
        ?.code,
    ).toBe('invalid');
  });
});

describe('ui', () => {
  it('clamps the height', async () => {
    const t = setup({ maxHeight: 400 });
    expect((await t.ask(1, 'ui.resize', { height: 10 })).result).toEqual({
      height: 80,
    });
    expect((await t.ask(2, 'ui.resize', { height: 9999 })).result).toEqual({
      height: 400,
    });
    expect(t.ui.resize).toHaveBeenLastCalledWith(400);
    expect((await t.ask(3, 'ui.resize', { height: 'big' })).error?.code).toBe(
      'invalid',
    );
    expect((await t.ask(4, 'ui.resize', { height: NaN })).error?.code).toBe(
      'invalid',
    );
  });
  it('shows toasts as text, limited in length and number', async () => {
    const t = setup();
    expect(
      (await t.ask(1, 'ui.toast', { kind: 'info', message: 'x'.repeat(201) }))
        .error?.code,
    ).toBe('invalid');
    expect(
      (await t.ask(2, 'ui.toast', { kind: 'loud', message: 'hi' })).error?.code,
    ).toBe('invalid');
    expect(
      (await t.ask(3, 'ui.toast', { kind: 'info', message: '<b>hi</b>' }))
        .result,
    ).toEqual({});
    expect(t.ui.toast).toHaveBeenCalledWith('info', '<b>hi</b>');
    await t.ask(4, 'ui.toast', { kind: 'success', message: 'two' });
    await t.ask(5, 'ui.toast', { kind: 'success', message: 'three' });
    expect(
      (await t.ask(6, 'ui.toast', { kind: 'success', message: 'four' })).error
        ?.code,
    ).toBe('rate_limited');
  });
  it('lets the toast window pass', async () => {
    let clock = 0;
    const t = setup({ now: () => clock });
    for (let i = 1; i <= 3; i++)
      await t.ask(i, 'ui.toast', { kind: 'info', message: 'a' });
    clock += LIMITS.toastWindowMs;
    expect(
      (await t.ask(9, 'ui.toast', { kind: 'info', message: 'a' })).result,
    ).toEqual({});
  });
  it('navigates only to places inside work', async () => {
    const t = setup();
    expect(
      (await t.ask(1, 'ui.navigate', { to: { type: 'issue', key: 'WORK-12' } }))
        .result,
    ).toEqual({});
    expect(t.ui.navigate).toHaveBeenCalledWith({
      type: 'issue',
      key: 'WORK-12',
    });
    for (const [i, to] of [
      { type: 'url', href: 'https://evil.example' },
      { type: 'issue', key: 'javascript:alert(1)' },
      { type: 'issue', key: '../x' },
      { type: 'project', key: 'a/b' },
      'https://evil.example',
      null,
    ].entries())
      expect((await t.ask(i + 10, 'ui.navigate', { to })).error?.code).toBe(
        'invalid',
      );
    expect(t.ui.navigate).toHaveBeenCalledTimes(1);
  });
  it('closes on request', async () => {
    const t = setup();
    await t.ask(1, 'ui.close');
    expect(t.ui.close).toHaveBeenCalled();
  });
});

describe('connection', () => {
  it('reports ready once', async () => {
    const t = setup();
    t.send({ method: 'ready' });
    t.send({ method: 'ready' });
    await t.tick();
    expect(t.onReady).toHaveBeenCalledTimes(1);
  });
  it('sends events to the page', async () => {
    const t = setup();
    t.host.emit('theme.changed', { mode: 'light', accent: '#000000' });
    await t.tick();
    expect(t.inbox).toContainEqual({
      event: 'theme.changed',
      data: { mode: 'light', accent: '#000000' },
    });
  });
  it('answers once and rejects a reused id in flight', async () => {
    let release: (v: unknown) => void = () => undefined;
    const get = vi
      .fn<(...a: unknown[]) => Promise<unknown>>()
      .mockReturnValue(new Promise((r) => (release = r)));
    const t = setup({ handlers: { 'storage.get': get } }, [
      'ui:contribute',
      'storage:own',
    ]);
    t.send({
      id: 1,
      method: 'storage.get',
      params: { key: 'a', scope: 'user' },
    });
    t.send({
      id: 1,
      method: 'storage.get',
      params: { key: 'a', scope: 'user' },
    });
    await t.tick();
    expect(t.inbox.filter((m) => m.id === 1)).toHaveLength(1);
    expect(get).toHaveBeenCalledTimes(1);
    release({ value: 1, version: 1 });
    await t.tick();
    expect(t.inbox.filter((m) => m.id === 1)).toHaveLength(2);
  });
  it('limits the requests in flight', async () => {
    const get = vi
      .fn<(...a: unknown[]) => Promise<unknown>>()
      .mockReturnValue(new Promise(() => undefined));
    const t = setup({ handlers: { 'storage.get': get } }, [
      'ui:contribute',
      'storage:own',
    ]);
    for (let i = 1; i <= LIMITS.inFlight + 1; i++)
      t.send({
        id: i,
        method: 'storage.get',
        params: { key: 'a', scope: 'user' },
      });
    await t.tick();
    expect(get).toHaveBeenCalledTimes(LIMITS.inFlight);
    expect(t.inbox.find((m) => m.id === LIMITS.inFlight + 1)).toMatchObject({
      error: { code: 'rate_limited' },
    });
  });
  it('limits the rate and lets it recover', async () => {
    let clock = 0;
    const t = setup({ now: () => clock });
    for (let i = 1; i <= LIMITS.burst; i++) {
      t.send({ id: i, method: 'context.get' });
      if (i % 10 === 0) await t.tick();
    }
    t.send({ id: 1000, method: 'context.get' });
    await t.tick();
    expect(t.inbox.find((m) => m.id === 1000)).toMatchObject({
      error: { code: 'rate_limited' },
    });
    clock += 1000;
    expect((await t.ask(1001, 'context.get')).result).toBeTruthy();
  });
  it('ends the connection after repeated violations', async () => {
    const t = setup();
    for (let i = 0; i < LIMITS.violations; i++) t.send('not a request');
    await t.tick();
    expect(t.onEnd).toHaveBeenCalledWith('violations');
    expect(t.hp.closed).toBe(true);
    t.hp.onmessage?.({ data: { id: 5, method: 'context.get' } });
    await t.tick();
    expect(t.inbox.find((m) => m.id === 5)).toBeUndefined();
  });
  it('refuses an oversized message', async () => {
    const t = setup();
    t.send({
      id: 1,
      method: 'ui.toast',
      params: { kind: 'info', message: 'a'.repeat(LIMITS.messageBytes) },
    });
    await t.tick();
    expect(t.inbox.find((m) => m.id === 1)).toMatchObject({
      error: { code: 'too_large' },
    });
    expect(t.ui.toast).not.toHaveBeenCalled();
  });
  it('turns a too large answer into an error', async () => {
    const get = vi
      .fn<(...a: unknown[]) => Promise<unknown>>()
      .mockResolvedValue({ value: 'a'.repeat(LIMITS.messageBytes) });
    const t = setup({ handlers: { 'storage.get': get } }, [
      'ui:contribute',
      'storage:own',
    ]);
    expect(
      (await t.ask(1, 'storage.get', { key: 'a', scope: 'user' })).error?.code,
    ).toBe('too_large');
  });
  it('replaces an earlier connection, and sends nothing after close', async () => {
    const t = setup();
    const second = pair();
    t.host.connect(second.host);
    expect(t.hp.closed).toBe(true);
    expect(t.onEnd).not.toHaveBeenCalled();
    const inbox: unknown[] = [];
    second.page.onmessage = (e) => inbox.push(e.data);
    t.host.close();
    t.host.emit('x', 1);
    await t.tick();
    expect(inbox).toEqual([]);
    expect(second.host.closed).toBe(true);
  });
  it('rejects params that are not an object', async () => {
    const t = setup();
    expect((await t.ask(1, 'ui.close', [1])).error?.code).toBe('invalid');
  });
});

describe('jsonBytes', () => {
  it('counts bytes and refuses what is not JSON', () => {
    expect(jsonBytes('é')).toBe(4);
    expect(jsonBytes(undefined)).toBeNull();
    const loop: Record<string, unknown> = {};
    loop.self = loop;
    expect(jsonBytes(loop)).toBeNull();
  });
});
