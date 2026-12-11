import { slateNodesToInsertDelta } from '@slate-yjs/core';
import { Awareness, removeAwarenessStates } from 'y-protocols/awareness';
import * as Y from 'yjs';
import { apiFetchStream } from '../../api/stream';
import { collabPresence, syncCollab } from '../../api/generated/cards/cards';
import type {
  PresenceBody,
  SyncBody,
  SyncOut,
} from '../../api/generated/model';
import { ApiError } from '../../api/fetcher';
import { colorFor, peersOf, type Peer } from '../../lib/presence';
import { cleanDoc, type Doc } from '../../lib/rich';

/** The document lives in this shared text of the Yjs document (`@slate-yjs`'s format). */
export const FRAGMENT = 'content';

/** The shared text the editor is bound to. */
export function sharedRoot(doc: Y.Doc): Y.XmlText {
  return doc.get(FRAGMENT, Y.XmlText) as Y.XmlText;
}

/** A Yjs document holding these blocks, as the first editor of a document seeds it. */
export function seedDoc(blocks: Doc): Y.Doc {
  const seed = new Y.Doc();
  sharedRoot(seed).applyDelta(
    slateNodesToInsertDelta(cleanDoc(blocks) as never),
  );
  return seed;
}

/**
 * Carets travel as `{anchor, head}` (what the server relays); the editor keeps them as
 * `{anchor, focus}`.
 */
export function cursorOut(c: unknown): PresenceBody['cursor'] {
  if (!c || typeof c !== 'object') return null;
  const { anchor, focus } = c as { anchor?: unknown; focus?: unknown };
  return anchor && focus
    ? ({ anchor, head: focus } as PresenceBody['cursor'])
    : null;
}

export function cursorIn(c: unknown): unknown {
  if (!c || typeof c !== 'object') return null;
  const { anchor, head } = c as { anchor?: unknown; head?: unknown };
  return anchor && head ? { anchor, focus: head } : null;
}

export type CollabStatus = 'connecting' | 'live' | 'offline';

type Response<T> = { status: number; data: T | unknown };
type Init = { keepalive?: boolean };

/**
 * Where a shared document lives on the server. Issue fields use `cardEndpoints`; other documents
 * (wiki pages) bring their own, with the same protocol.
 */
export type CollabEndpoints = {
  sync: (body: SyncBody, init?: Init) => Promise<Response<SyncOut>>;
  presence: (body: PresenceBody, init?: Init) => Promise<Response<unknown>>;
  /** The server-sent event stream with updates, resets and presence. */
  events: string;
};

export function cardEndpoints(cardId: string, slug: string): CollabEndpoints {
  return {
    sync: (body, init) => syncCollab(cardId, slug, body, init),
    presence: (body, init) => collabPresence(cardId, slug, body, init),
    events: `/api/v1/cards/${cardId}/collab/${slug}/events`,
  };
}

type PresenceEvent = {
  client?: number;
  user?: { id?: string; name?: string };
  cursor?: unknown;
  hello?: boolean;
  gone?: boolean;
};

/** Caret moves are sent at most this often. */
const PRESENCE_EVERY_MS = 150;

const b64 = (bytes: Uint8Array) => {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000)
    s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
};
const unb64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

/**
 * Keeps one Yjs document in step with the server: it pushes local changes (batched), pulls what is
 * missing, and follows the other editors through a server-sent event stream. All traffic is plain
 * HTTPS requests with the normal bearer token, so no extra connection type is needed.
 *
 * `onReset` fires when the field was changed outside the editor: the session is over and the
 * caller should start a new one from the card's current content.
 *
 * `awareness` holds who else is editing and where: the editor draws their carets from it. Only the
 * caret is sent; name and colour of the others come from the server, never from them.
 */
export class CollabClient {
  readonly doc = new Y.Doc();
  readonly awareness = new Awareness(this.doc);
  private presenceTimer: ReturnType<typeof setTimeout> | undefined;
  private presenceAt = 0;
  private pending: Uint8Array[] = [];
  private pushing = false;
  private pushTimer: ReturnType<typeof setTimeout> | undefined;
  private stopped = false;
  private abort = new AbortController();
  private unsaved = false;

  constructor(
    private readonly endpoints: CollabEndpoints,
    private readonly seedBlocks: () => Doc,
    private readonly hooks: {
      onStatus: (s: CollabStatus) => void;
      onReset: () => void;
      onLocalChange: () => void;
      onPeers?: (peers: Peer[]) => void;
    },
  ) {
    this.doc.on('update', (update: Uint8Array, origin: unknown) => {
      if (origin === 'remote') return;
      this.pending.push(update);
      this.unsaved = true;
      this.hooks.onLocalChange();
      this.schedulePush();
    });
    // Our own state changed (caret moved, or the 15 s renewal that keeps us visible): tell the others.
    this.awareness.on(
      'update',
      (
        { added, updated }: { added: number[]; updated: number[] },
        origin: unknown,
      ) => {
        const own = this.doc.clientID;
        if (
          origin === 'local' &&
          (added.includes(own) || updated.includes(own))
        )
          this.schedulePresence();
      },
    );
    // Closing the tab or navigating away unloads the page without any cleanup running: say goodbye
    // here too, or the others would show our caret until their 30 s timeout.
    if (typeof window !== 'undefined')
      window.addEventListener('pagehide', this.sayGoodbye);
    this.awareness.on('change', () =>
      this.hooks.onPeers?.(
        peersOf(
          this.awareness.getStates() as Map<number, Record<string, unknown>>,
          this.doc.clientID,
        ),
      ),
    );
  }

  /** Are there edits made here that the card's saved data has not seen yet? */
  hasUnsavedEdits(): boolean {
    return this.unsaved;
  }

  /** Marks the edits as handed over for saving; pass `true` again if saving failed. */
  setUnsaved(value: boolean) {
    this.unsaved = value;
  }

  /** Resolves once the document holds the server's state; the editor can be created then. */
  async start(): Promise<void> {
    let res = await this.sync({
      state_vector: b64(Y.encodeStateVector(this.doc)),
    });
    if (res.empty) {
      // First editor: seed from the card's content. A concurrent seed from someone else wins and
      // ours is ignored by the server, so the text never doubles.
      const seed = seedDoc(this.seedBlocks());
      res = await this.sync({
        seed: b64(Y.encodeStateAsUpdate(seed)),
        state_vector: b64(Y.encodeStateVector(this.doc)),
      });
    }
    this.apply(res.update);
    this.hooks.onStatus('live');
    void this.follow();
    this.sendPresence(true);
  }

  stop() {
    this.stopped = true;
    this.abort.abort();
    clearTimeout(this.pushTimer);
    // Leaving the card while the last keystrokes still wait for their batch must not lose them:
    // send them one last time (`keepalive` lets the request outlive a closing page).
    const last = this.pending.splice(0);
    if (last.length > 0) {
      void this.endpoints
        .sync({ update: b64(Y.mergeUpdates(last)) }, { keepalive: true })
        .catch(() => {
          /* best effort: the page is going away */
        });
    }
    // The others stop showing our caret now instead of after their 30 s timeout.
    this.sayGoodbye();
    if (typeof window !== 'undefined')
      window.removeEventListener('pagehide', this.sayGoodbye);
    this.awareness.destroy();
    this.doc.destroy();
  }

  private apply(update: string) {
    if (update) Y.applyUpdate(this.doc, unb64(update), 'remote');
  }

  private async sync(body: SyncBody): Promise<SyncOut> {
    const res = await this.endpoints.sync(body);
    if (res.status !== 200) throw new ApiError(res.status, res.data);
    return res.data as SyncOut;
  }

  private readonly sayGoodbye = () => {
    clearTimeout(this.presenceTimer);
    this.presenceTimer = undefined;
    void this.endpoints
      .presence(
        { client: this.doc.clientID, cursor: null, gone: true },
        { keepalive: true }, // outlives the closing page
      )
      .catch(() => undefined);
  };

  /** Sends where our caret is, at most every `PRESENCE_EVERY_MS`, always the latest state. */
  private schedulePresence() {
    if (this.stopped || this.presenceTimer) return;
    const wait = Math.max(0, this.presenceAt + PRESENCE_EVERY_MS - Date.now());
    this.presenceTimer = setTimeout(() => {
      this.presenceTimer = undefined;
      this.sendPresence(false);
    }, wait);
  }

  /** `hello` asks the others to answer with their own presence (we just joined or reconnected). */
  private sendPresence(hello: boolean) {
    if (this.stopped) return;
    this.presenceAt = Date.now();
    const state = this.awareness.getLocalState();
    void this.endpoints
      .presence({
        client: this.doc.clientID,
        cursor: cursorOut(state?.cursor),
        hello,
      })
      .catch(() => undefined); // presence is best effort; the next caret move tries again
  }

  /** Another editor's presence, as the server relayed it. */
  private onPresence(ev: PresenceEvent) {
    const client = ev.client;
    if (typeof client !== 'number' || client === this.doc.clientID) return;
    if (ev.gone) {
      removeAwarenessStates(this.awareness, [client], 'remote');
      return;
    }
    if (ev.hello) this.schedulePresence(); // a newcomer: show ourselves to them
    const { id, name } = ev.user ?? {};
    if (typeof id !== 'string' || typeof name !== 'string') return;
    // The same bookkeeping `applyAwarenessUpdate` does, for a state that arrives as JSON.
    const known = this.awareness.states.has(client);
    const meta = this.awareness.meta.get(client);
    this.awareness.states.set(client, {
      user: { id, name, color: colorFor(id) },
      cursor: cursorIn(ev.cursor),
    });
    this.awareness.meta.set(client, {
      clock: (meta?.clock ?? 0) + 1,
      lastUpdated: Date.now(),
    });
    const change = {
      added: known ? [] : [client],
      updated: known ? [client] : [],
      removed: [],
    };
    this.awareness.emit('change', [change, 'remote']);
    this.awareness.emit('update', [change, 'remote']);
  }

  private schedulePush() {
    clearTimeout(this.pushTimer);
    this.pushTimer = setTimeout(() => void this.push(), 120);
  }

  /** Sends what has not been sent; failed batches stay queued and are retried. */
  async push(): Promise<void> {
    if (this.pushing || this.stopped || this.pending.length === 0) return;
    this.pushing = true;
    const batch = this.pending.splice(0);
    try {
      const res = await this.sync({
        update: b64(Y.mergeUpdates(batch)),
        state_vector: b64(Y.encodeStateVector(this.doc)),
      });
      this.apply(res.update);
      this.hooks.onStatus('live');
    } catch (e) {
      this.pending.unshift(...batch);
      if (e instanceof ApiError && e.status === 409)
        return this.hooks.onReset(); // the session document is gone
      this.hooks.onStatus('offline');
      this.pushTimer = setTimeout(() => void this.push(), 2000);
    } finally {
      this.pushing = false;
      if (this.pending.length > 0 && !this.stopped) this.schedulePush();
    }
  }

  /** Follows the stream, and after any interruption catches up and follows again. */
  private async follow() {
    let wait = 500;
    while (!this.stopped) {
      try {
        await apiFetchStream(this.endpoints.events, this.abort.signal, (data) =>
          this.onEvent(data),
        );
        wait = 500; // the server ends streams now and then on purpose
      } catch {
        if (this.stopped) return;
        this.hooks.onStatus('offline');
        wait = Math.min(wait * 2, 15_000);
      }
      if (this.stopped) return;
      await new Promise((r) => setTimeout(r, wait));
      try {
        const res = await this.sync({
          state_vector: b64(Y.encodeStateVector(this.doc)),
        });
        if (res.empty) return this.hooks.onReset();
        this.apply(res.update);
        this.hooks.onStatus('live');
        this.sendPresence(true); // what we missed of the others while away
      } catch {
        this.hooks.onStatus('offline');
      }
    }
  }

  private onEvent(data: string) {
    try {
      const ev = JSON.parse(data) as { t: string; u?: string } & PresenceEvent;
      if (ev.t === 'update' && ev.u) this.apply(ev.u);
      else if (ev.t === 'reset') this.hooks.onReset();
      else if (ev.t === 'presence') this.onPresence(ev);
    } catch {
      // not ours
    }
  }
}
