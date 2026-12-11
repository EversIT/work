import { YjsEditor } from '@slate-yjs/core';
import { createPlateEditor } from 'platejs/react';
import { describe, expect, it } from 'vitest';
import { Awareness } from 'y-protocols/awareness';
import * as Y from 'yjs';
import { cleanDoc, plainText, type Doc } from '../../lib/rich';
import { collabPlugin, ensureBlockIds } from '../editor/collab-plugin';
import { editorPlugins } from '../editor/editor-kit';
import { cursorOut, seedDoc, sharedRoot } from './collab-client';

/** An editor bound to a Yjs document the way `CollabField` binds it. */
function bind(doc: Y.Doc) {
  const awareness = new Awareness(doc);
  const plate = createPlateEditor({
    plugins: [
      ...editorPlugins({ document: false, placeholder: '' }),
      collabPlugin(sharedRoot(doc), awareness),
    ],
  });
  YjsEditor.connect(plate as unknown as YjsEditor);
  return { plate, awareness };
}

/**
 * Two documents that pass their updates to each other, like two browsers through the server.
 * With `delayed`, updates wait until `deliver()`: both people edit before seeing the other's edit.
 */
function pair(seed: Doc, delayed = false) {
  const a = seedDoc(seed);
  const b = new Y.Doc();
  Y.applyUpdate(b, Y.encodeStateAsUpdate(a));
  const queue: (() => void)[] = [];
  const link = (from: Y.Doc, to: Y.Doc) =>
    from.on('update', (u: Uint8Array, origin: unknown) => {
      if (origin === 'remote') return;
      const send = () => Y.applyUpdate(to, u, 'remote');
      if (delayed) queue.push(send);
      else send();
    });
  link(a, b);
  link(b, a);
  const deliver = () => queue.splice(0).forEach((send) => send());
  return { a: bind(a), b: bind(b), deliver };
}

/** Slate hands edits on (and slate-yjs sends them) in a microtask after they are made. */
const settle = () => new Promise((r) => setTimeout(r, 0));

const text = (e: { children: unknown }) =>
  plainText(cleanDoc(e.children as Doc));

describe('live editing', () => {
  it('starts both editors from the stored document', () => {
    const { a, b } = pair([
      { type: 'h1', children: [{ text: 'Plan' }] },
      {
        type: 'p',
        children: [{ text: 'first ', bold: true }, { text: 'step' }],
      },
    ]);
    expect(text(a.plate)).toBe('Plan\nfirst step\n');
    expect(cleanDoc(b.plate.children as Doc)).toEqual(
      cleanDoc(a.plate.children as Doc),
    );
  });

  it("shows one person's typing, formatting and new blocks to the other", async () => {
    const { a, b } = pair([{ type: 'p', children: [{ text: 'Hello' }] }]);
    a.plate.tf.insertText(' from A', { at: { path: [0, 0], offset: 5 } });
    await settle();
    expect(text(b.plate)).toBe('Hello from A\n');

    b.plate.tf.insertNodes(
      { type: 'callout', variant: 'warning', children: [{ text: 'Careful' }] },
      { at: [1] },
    );
    b.plate.tf.setNodes(
      { bold: true },
      {
        at: {
          anchor: { path: [0, 0], offset: 0 },
          focus: { path: [0, 0], offset: 5 },
        },
        match: (n) => 'text' in n,
        split: true,
      },
    );
    await settle();
    const seen = cleanDoc(a.plate.children as Doc);
    expect(seen[0].children[0]).toEqual({ text: 'Hello', bold: true });
    expect(seen[1]).toMatchObject({ type: 'callout', variant: 'warning' });
    expect(cleanDoc(b.plate.children as Doc)).toEqual(seen);
  });

  it('keeps edits made at the same time by both, without losing or doubling text', async () => {
    const { a, b, deliver } = pair(
      [{ type: 'p', children: [{ text: 'ab' }] }],
      true,
    );
    a.plate.tf.insertText('1', { at: { path: [0, 0], offset: 0 } });
    b.plate.tf.insertText('2', { at: { path: [0, 0], offset: 2 } });
    await settle();
    deliver();
    await settle();
    expect(text(a.plate)).toBe('1ab2\n');
    expect(text(b.plate)).toBe('1ab2\n');
  });

  it('sends the caret in the form the server relays', async () => {
    const { a } = pair([{ type: 'p', children: [{ text: 'Hello' }] }]);
    a.plate.tf.select({ path: [0, 0], offset: 2 });
    await settle();
    const sent = cursorOut(a.awareness.getLocalState()?.cursor) as {
      anchor: Record<string, unknown>;
      head: Record<string, unknown>;
    };
    expect(Object.keys(sent).sort()).toEqual(['anchor', 'head']);
    // Only the keys the server's `relative_position` accepts.
    for (const pos of [sent.anchor, sent.head])
      for (const k of Object.keys(pos))
        expect(['type', 'tname', 'item', 'assoc']).toContain(k);
  });

  it('gives every block its own id, the same for everybody, so blocks can be dragged', async () => {
    const { a, b } = pair([
      { type: 'p', children: [{ text: 'one' }] },
      { type: 'p', children: [{ text: 'two' }] },
    ]);
    ensureBlockIds(a.plate);
    a.plate.tf.select({ path: [1, 0], offset: 3 });
    a.plate.tf.splitNodes({ always: true }); // Enter at the end of "two"
    a.plate.tf.insertText('three');
    await settle();
    const ids = (e: { children: unknown[] }) =>
      e.children.map((n) => (n as { id?: string }).id);
    expect(ids(a.plate).every(Boolean)).toBe(true);
    expect(new Set(ids(a.plate)).size).toBe(3);
    expect(ids(b.plate)).toEqual(ids(a.plate));
  });
});
