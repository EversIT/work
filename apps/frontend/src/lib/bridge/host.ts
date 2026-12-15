/**
 * The host side of the bridge between work and an app's page (protocol 1, see the SDK's
 * docs/bridge.md). The page runs in a sandboxed frame with no token and no network; everything it
 * can do arrives here as a message over a MessageChannel port, and this file decides.
 *
 * Every message is hostile input: its size and shape are checked first, the method must be known,
 * the scope must be granted, the parameters must be valid, and only then does anything happen.
 * Methods that need the server (storage, REST calls, the app's own back end) are handlers that the
 * caller supplies; without one the host does not offer the method.
 */

export const PROTOCOL = 1;

export const LIMITS = {
  /** A message in either direction, as JSON. */
  messageBytes: 256 * 1024,
  inFlight: 20,
  /** Requests per second per frame, and how many may come at once. */
  ratePerSecond: 30,
  burst: 60,
  toastsPerWindow: 3,
  toastWindowMs: 10_000,
  toastChars: 200,
  /** Rule breaks (flooding, malformed messages) before the connection is ended. */
  violations: 10,
  minHeight: 80,
  defaultMaxHeight: 1200,
  storageValueBytes: 64 * 1024,
  storageKeyChars: 128,
  storageListMax: 100,
} as const;

export type ErrorCode =
  | 'forbidden'
  | 'not_found'
  | 'invalid'
  | 'too_large'
  | 'rate_limited'
  | 'quota_exceeded'
  | 'conflict'
  | 'unsupported'
  | 'unavailable'
  | 'internal';

/** What a handler throws to answer with a specific error; anything else becomes `internal`. */
export class BridgeHostError extends Error {
  constructor(
    readonly code: ErrorCode,
    message: string,
  ) {
    super(message);
    this.name = 'BridgeHostError';
  }
}

/** The part of a MessagePort the host uses; a test can stand in for it. */
export interface PortLike {
  postMessage(data: unknown): void;
  onmessage: ((e: { data: unknown }) => void) | null;
  close(): void;
  start?(): void;
}

export type NavigateTarget =
  | { type: 'issue'; key: string }
  | { type: 'project'; key: string }
  | { type: 'appPage'; pageId: string };

export type Scope = string;

export interface HostContext {
  app: { id: string; version: string; installationId: string };
  placement: { type: string; id: string };
  locale: string;
  theme: { mode: 'light' | 'dark'; accent: string };
  /** Everything the host knows; fields beyond the base ones reach the page only with the scope. */
  user: { id: string; displayName: string; [k: string]: unknown };
  issue?: { id: string; key: string; [k: string]: unknown };
  project?: { id: string; key: string; [k: string]: unknown };
  args?: Record<string, unknown>;
}

export interface StorageParams {
  key: string;
  scope: 'user' | 'app';
}

export interface RestParams {
  method: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';
  path: string;
  query: Record<string, string | number | boolean>;
  body?: unknown;
}

type Json = unknown;

/** The server-backed methods. Each gets validated parameters and the granted scopes. */
export interface Handlers {
  'storage.get'?: (p: StorageParams) => Promise<Json>;
  'storage.set'?: (
    p: StorageParams & { value: Json; ifVersion?: number },
  ) => Promise<Json>;
  'storage.delete'?: (
    p: StorageParams & { ifVersion?: number },
  ) => Promise<Json>;
  'storage.list'?: (p: {
    scope: 'user' | 'app';
    prefix?: string;
    limit: number;
    cursor?: string;
  }) => Promise<Json>;
  'api.request'?: (p: RestParams, scopes: ReadonlySet<Scope>) => Promise<Json>;
  'app.call'?: (p: RestParams) => Promise<Json>;
}

export interface UiActions {
  resize(height: number): void;
  toast(kind: 'info' | 'success' | 'error', message: string): void;
  navigate(target: NavigateTarget): void;
  close(): void;
}

export type EndReason = 'violations' | 'closed';

export interface HostOptions {
  scopes: readonly Scope[];
  context: () => HostContext;
  ui: UiActions;
  /** The manifest's `height` maximum. */
  maxHeight?: number;
  handlers?: Handlers;
  onReady?: () => void;
  onEnd?: (reason: EndReason) => void;
  /** Clock for the rate limits; a test replaces it. */
  now?: () => number;
}

export interface Connection {
  /** Sends an event to the page. */
  emit(event: string, data: unknown): void;
  close(): void;
}

export interface BridgeHost {
  capabilities: string[];
  /** Takes over a port; a previous connection of the same host is closed. */
  connect(port: PortLike): Connection;
  emit(event: string, data: unknown): void;
  close(): void;
}

const KEY = /^[A-Za-z0-9._:/-]{1,128}$/;
const ISSUE_KEY = /^[A-Za-z][A-Za-z0-9_]*-\d+$/;
const PROJECT_KEY = /^[A-Za-z][A-Za-z0-9_]{0,31}$/;
const PAGE_ID = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
const HTTP_METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE'] as const;

const bad = (message: string) => new BridgeHostError('invalid', message);
const isObject = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v);

const encoder = new TextEncoder();
/** The JSON size of a value, or null if it is not JSON at all. */
export function jsonBytes(value: unknown): number | null {
  try {
    const s = JSON.stringify(value);
    return s === undefined ? null : encoder.encode(s).length;
  } catch {
    return null;
  }
}

function storageParams(p: Record<string, unknown>): StorageParams {
  if (typeof p.key !== 'string' || !KEY.test(p.key))
    throw bad('key must be 1 to 128 characters of A-Za-z0-9._:/-');
  if (p.scope !== 'user' && p.scope !== 'app')
    throw bad('scope must be "user" or "app"');
  return { key: p.key, scope: p.scope };
}

function ifVersion(p: Record<string, unknown>): number | undefined {
  if (p.ifVersion === undefined) return undefined;
  if (!Number.isInteger(p.ifVersion) || (p.ifVersion as number) < 0)
    throw bad('ifVersion must be a whole number');
  return p.ifVersion as number;
}

function restParams(p: Record<string, unknown>): RestParams {
  const method = p.method ?? 'GET';
  if (!HTTP_METHODS.includes(method as (typeof HTTP_METHODS)[number]))
    throw bad('method must be GET, POST, PUT, PATCH or DELETE');
  const path = p.path;
  if (typeof path !== 'string' || !path.startsWith('/') || path.length > 2000)
    throw bad('path must start with /');
  // Relative to the API: no scheme or host, no query in the path, no way up and out.
  if (
    /[?#\\]|\/\/|:/.test(path) ||
    path.split('/').some((s) => s === '..' || s === '.')
  )
    throw bad('path is not allowed');
  if (/%2e|%2f|%5c/i.test(path)) throw bad('path is not allowed');
  const query: RestParams['query'] = {};
  if (p.query !== undefined) {
    if (!isObject(p.query)) throw bad('query must be an object');
    for (const [k, v] of Object.entries(p.query)) {
      if (!['string', 'number', 'boolean'].includes(typeof v))
        throw bad('query values must be text, numbers or booleans');
      query[k] = v as string | number | boolean;
    }
  }
  return {
    method: method as RestParams['method'],
    path,
    query,
    body: p.body,
  };
}

function navigateTarget(p: Record<string, unknown>): NavigateTarget {
  const to = p.to;
  if (!isObject(to)) throw bad('to must be an object');
  if (
    to.type === 'issue' &&
    typeof to.key === 'string' &&
    ISSUE_KEY.test(to.key)
  )
    return { type: 'issue', key: to.key };
  if (
    to.type === 'project' &&
    typeof to.key === 'string' &&
    PROJECT_KEY.test(to.key)
  )
    return { type: 'project', key: to.key };
  if (
    to.type === 'appPage' &&
    typeof to.pageId === 'string' &&
    PAGE_ID.test(to.pageId)
  )
    return { type: 'appPage', pageId: to.pageId };
  throw bad('to must be an issue, a project or an app page');
}

/** What the page may see of the context, by the scopes it holds. */
export function visibleContext(
  c: HostContext,
  scopes: ReadonlySet<Scope>,
): Record<string, unknown> {
  const pick = (
    o: { [k: string]: unknown } | undefined,
    base: string[],
    scope: string,
  ) => {
    if (!o) return undefined;
    if (scopes.has(scope)) return { ...o };
    return Object.fromEntries(base.filter((k) => k in o).map((k) => [k, o[k]]));
  };
  const out: Record<string, unknown> = {
    protocol: PROTOCOL,
    app: c.app,
    placement: c.placement,
    locale: c.locale,
    theme: c.theme,
    user: pick(c.user, ['id', 'displayName'], 'read:user'),
    args: c.args ?? {},
  };
  const issue = pick(c.issue, ['id', 'key'], 'read:issue');
  if (issue) out.issue = issue;
  const project = pick(c.project, ['id', 'key'], 'read:project');
  if (project) out.project = project;
  return out;
}

export function createBridgeHost(opts: HostOptions): BridgeHost {
  const scopes: ReadonlySet<Scope> = new Set(opts.scopes);
  const now = opts.now ?? (() => Date.now());
  const handlers = opts.handlers ?? {};
  const maxHeight = Math.max(
    LIMITS.minHeight,
    opts.maxHeight ?? LIMITS.defaultMaxHeight,
  );

  // method -> the scope it needs, and what it does
  type Method = {
    scope?: Scope;
    run: (p: Record<string, unknown>) => Promise<unknown> | unknown;
  };
  const methods: Record<string, Method> = {
    'context.get': {
      scope: 'ui:contribute',
      run: () => visibleContext(opts.context(), scopes),
    },
    'ui.resize': { scope: 'ui:contribute', run: () => undefined },
    'ui.toast': { scope: 'ui:contribute', run: () => undefined },
    'ui.navigate': { scope: 'ui:contribute', run: () => undefined },
    'ui.close': { scope: 'ui:contribute', run: () => undefined },
  };
  const storage = (name: keyof Handlers & `storage.${string}`) => {
    const h = handlers[name];
    if (!h) return;
    methods[name] = {
      scope: 'storage:own',
      run: (p) => {
        if (name === 'storage.get')
          return handlers['storage.get']!(storageParams(p));
        if (name === 'storage.set') {
          if (!('value' in p)) throw bad('value is required');
          const size = jsonBytes(p.value);
          if (size === null) throw bad('value must be JSON');
          if (size > LIMITS.storageValueBytes)
            throw new BridgeHostError('too_large', 'value is over 64 KiB');
          return handlers['storage.set']!({
            ...storageParams(p),
            value: p.value,
            ifVersion: ifVersion(p),
          });
        }
        if (name === 'storage.delete')
          return handlers['storage.delete']!({
            ...storageParams(p),
            ifVersion: ifVersion(p),
          });
        if (p.scope !== 'user' && p.scope !== 'app')
          throw bad('scope must be "user" or "app"');
        if (
          p.prefix !== undefined &&
          (typeof p.prefix !== 'string' ||
            p.prefix.length > LIMITS.storageKeyChars)
        )
          throw bad('prefix must be text');
        if (p.cursor !== undefined && typeof p.cursor !== 'string')
          throw bad('cursor must be text');
        const limit = p.limit === undefined ? LIMITS.storageListMax : p.limit;
        if (!Number.isInteger(limit) || (limit as number) < 1)
          throw bad('limit must be a whole number from 1');
        return handlers['storage.list']!({
          scope: p.scope,
          prefix: p.prefix as string | undefined,
          limit: Math.min(limit as number, LIMITS.storageListMax),
          cursor: p.cursor as string | undefined,
        });
      },
    };
  };
  storage('storage.get');
  storage('storage.set');
  storage('storage.delete');
  storage('storage.list');
  if (handlers['api.request'])
    methods['api.request'] = {
      run: (p) => handlers['api.request']!(restParams(p), scopes),
    };
  if (handlers['app.call'])
    methods['app.call'] = { run: (p) => handlers['app.call']!(restParams(p)) };

  const capabilities = Object.keys(methods);
  let current: Connection | null = null;

  function connect(port: PortLike): Connection {
    current?.close();
    let closed = false;
    let ready = false;
    let violations = 0;
    let inFlight = 0;
    const open = new Set<number>();
    let tokens: number = LIMITS.burst;
    let last = now();
    let toasts: number[] = [];

    const post = (data: unknown) => {
      if (closed) return;
      const size = jsonBytes(data);
      if (size === null || size > LIMITS.messageBytes) {
        // Never send what the page could not take; an answer that is too big becomes an error.
        const id = (data as { id?: number }).id;
        if (typeof id === 'number')
          port.postMessage({
            id,
            error: { code: 'too_large', message: 'The answer is too large' },
          });
        return;
      }
      port.postMessage(data);
    };
    const fail = (id: number, code: ErrorCode, message: string) =>
      post({ id, error: { code, message } });

    const close = (reason: EndReason = 'closed') => {
      if (closed) return;
      closed = true;
      port.onmessage = null;
      port.close();
      if (current === conn) current = null;
      // Only a connection the host ended itself is news; the caller closed the others.
      if (reason === 'violations') opts.onEnd?.(reason);
    };
    const violation = () => {
      if (++violations >= LIMITS.violations) close('violations');
    };

    const take = (): boolean => {
      const t = now();
      tokens = Math.min(
        LIMITS.burst,
        tokens + ((t - last) / 1000) * LIMITS.ratePerSecond,
      );
      last = t;
      if (tokens < 1) return false;
      tokens -= 1;
      return true;
    };

    async function request(
      id: number,
      name: string,
      params: Record<string, unknown>,
    ) {
      const m = Object.hasOwn(methods, name) ? methods[name] : undefined;
      if (!m) return fail(id, 'unsupported', `Unknown method ${name}`);
      if (m.scope && !scopes.has(m.scope))
        return fail(id, 'forbidden', `Scope ${m.scope} is not granted`);
      inFlight += 1;
      open.add(id);
      try {
        let result: unknown;
        if (name === 'ui.resize') {
          const h = params.height;
          if (typeof h !== 'number' || !Number.isFinite(h))
            throw bad('height must be a number');
          const height = Math.round(
            Math.min(maxHeight, Math.max(LIMITS.minHeight, h)),
          );
          opts.ui.resize(height);
          result = { height };
        } else if (name === 'ui.toast') {
          const { kind, message } = params;
          if (kind !== 'info' && kind !== 'success' && kind !== 'error')
            throw bad('kind must be info, success or error');
          if (
            typeof message !== 'string' ||
            message.trim() === '' ||
            [...message].length > LIMITS.toastChars
          )
            throw bad('message must be 1 to 200 characters');
          const t = now();
          toasts = toasts.filter((x) => t - x < LIMITS.toastWindowMs);
          if (toasts.length >= LIMITS.toastsPerWindow)
            throw new BridgeHostError('rate_limited', 'Too many messages');
          toasts.push(t);
          opts.ui.toast(kind, message);
          result = {};
        } else if (name === 'ui.navigate') {
          opts.ui.navigate(navigateTarget(params));
          result = {};
        } else if (name === 'ui.close') {
          opts.ui.close();
          result = {};
        } else {
          result = await m.run(params);
        }
        if (closed) return;
        post({ id, result: result === undefined ? null : result });
      } catch (e) {
        if (closed) return;
        if (e instanceof BridgeHostError) fail(id, e.code, e.message);
        else fail(id, 'internal', 'Something went wrong');
      } finally {
        inFlight -= 1;
        open.delete(id);
      }
    }

    const receive = (data: unknown) => {
      if (closed) return;
      const size = jsonBytes(data);
      const id =
        isObject(data) && Number.isInteger(data.id) && (data.id as number) > 0
          ? (data.id as number)
          : undefined;
      if (size === null || size > LIMITS.messageBytes) {
        violation();
        if (id !== undefined && !closed)
          fail(id, 'too_large', 'The message is too large');
        return;
      }
      if (!isObject(data) || typeof data.method !== 'string') {
        violation();
        if (id !== undefined && !closed) fail(id, 'invalid', 'Not a request');
        return;
      }
      if (data.id === undefined) {
        // A notification: only `ready` means anything.
        if (data.method === 'ready' && !ready) {
          ready = true;
          opts.onReady?.();
        }
        return;
      }
      if (id === undefined) {
        violation();
        return;
      }
      if (data.params !== undefined && !isObject(data.params)) {
        violation();
        return fail(id, 'invalid', 'params must be an object');
      }
      if (open.has(id)) {
        violation();
        return fail(id, 'invalid', 'This id is already in use');
      }
      if (!take() || inFlight >= LIMITS.inFlight) {
        violation();
        return fail(id, 'rate_limited', 'Too many requests');
      }
      void request(
        id,
        data.method,
        (data.params as Record<string, unknown>) ?? {},
      );
    };

    port.onmessage = (e) => receive(e.data);
    port.start?.();
    const conn: Connection = {
      emit: (event, data) => post({ event, data }),
      close: () => close('closed'),
    };
    current = conn;
    return conn;
  }

  return {
    capabilities,
    connect,
    emit: (event, data) => current?.emit(event, data),
    close: () => current?.close(),
  };
}
