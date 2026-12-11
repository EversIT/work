import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PresenceBody } from '../../api/generated/model';
import { colorFor, type Peer } from '../../lib/presence';
import {
  CollabClient,
  seedDoc,
  sharedRoot,
  type CollabEndpoints,
} from './collab-client';

const ADA = '0f8fad5b-d9cb-469f-a165-70867728950e';

function setup() {
  const sent: { body: PresenceBody; init?: { keepalive?: boolean } }[] = [];
  const peers: Peer[][] = [];
  const endpoints: CollabEndpoints = {
    sync: async () => ({
      status: 200,
      data: { empty: false, update: '', state_vector: '' },
    }),
    presence: async (body, init) => {
      sent.push({ body, init });
      return { status: 200, data: { ok: true } };
    },
    events: '/nowhere',
  };
  const client = new CollabClient(
    endpoints,
    () => [{ type: 'p', children: [{ text: '' }] }],
    {
      onStatus: () => undefined,
      onReset: () => undefined,
      onLocalChange: () => undefined,
      onPeers: (p) => peers.push(p),
    },
  );
  const event = (ev: object) =>
    client['onEvent'](JSON.stringify({ t: 'presence', ...ev }));
  return { client, sent, peers, event };
}

describe('CollabClient presence', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('shows others with the name the server gives and a colour of its own', () => {
    const { client, peers, event } = setup();
    event({
      client: 9,
      user: { id: ADA, name: 'Ada', color: '#000000' },
      cursor: null,
    });
    expect(client.awareness.getStates().get(9)).toEqual({
      user: { id: ADA, name: 'Ada', color: colorFor(ADA) },
      cursor: null,
    });
    expect(peers.at(-1)).toEqual([
      { id: ADA, name: 'Ada', color: colorFor(ADA) },
    ]);

    event({ client: 9, gone: true });
    expect(client.awareness.getStates().has(9)).toBe(false);
    expect(peers.at(-1)).toEqual([]);
    client.stop();
  });

  it('ignores its own echo and answers a newcomer', () => {
    const { client, sent, event } = setup();
    event({ client: client.doc.clientID, user: { id: 'x', name: 'Me' } });
    expect(client.awareness.getStates().has(client.doc.clientID)).toBe(true);
    expect(
      client.awareness.getStates().get(client.doc.clientID)?.user,
    ).toBeUndefined();

    event({ client: 5, hello: true, user: { id: ADA, name: 'Ada' } });
    vi.advanceTimersByTime(200);
    expect(sent).toHaveLength(1);
    expect(sent[0].body).toMatchObject({
      client: client.doc.clientID,
      hello: false,
    });
    client.stop();
  });

  it('sends caret moves at most every 150 ms, always the latest', () => {
    const { client, sent } = setup();
    for (let i = 0; i < 10; i++)
      client.awareness.setLocalStateField('cursor', {
        anchor: { assoc: 0 },
        focus: { assoc: i === 9 ? -1 : 0 },
      });
    vi.advanceTimersByTime(200);
    expect(sent).toHaveLength(1);
    expect(sent[0].body.cursor).toEqual({
      anchor: { assoc: 0 },
      head: { assoc: -1 },
    });
    client.stop();
  });

  it("turns carets of others into the editor's form", () => {
    const { client, event } = setup();
    const pos = {
      type: { client: 1, clock: 2 },
      tname: null,
      item: null,
      assoc: 0,
    };
    event({
      client: 5,
      user: { id: ADA, name: 'Ada' },
      cursor: { anchor: pos, head: pos },
    });
    expect(client.awareness.getStates().get(5)?.cursor).toEqual({
      anchor: pos,
      focus: pos,
    });
    client.stop();
  });

  it('seeds the shared text from stored blocks', () => {
    const doc = seedDoc([
      { type: 'h1', children: [{ text: 'Title' }] },
      { type: 'p', children: [{ text: 'hi ', bold: true }, { text: 'there' }] },
    ]);
    const delta = sharedRoot(doc).toDelta() as { insert: unknown }[];
    expect(delta).toHaveLength(2);
    expect(sharedRoot(doc).toString()).toContain('Title');
  });

  it('says goodbye when the page is closed or left without any cleanup', () => {
    const { client, sent } = setup();
    window.dispatchEvent(new Event('pagehide'));
    expect(sent.at(-1)?.body.gone).toBe(true);
    expect(sent.at(-1)?.init).toEqual({ keepalive: true });
    client.stop();
  });

  it('says goodbye when it stops, even while the page closes', () => {
    const { client, sent } = setup();
    client.stop();
    expect(sent.at(-1)).toEqual({
      body: { client: expect.any(Number), cursor: null, gone: true },
      init: { keepalive: true },
    });
  });
});
