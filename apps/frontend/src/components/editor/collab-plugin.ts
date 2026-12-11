import { withTCursors, withTYHistory, withTYjs } from '@platejs/yjs';
import {
  createSlatePlugin,
  ElementApi,
  nanoid,
  type Operation,
  type SlateEditor,
} from 'platejs';
import type { Awareness } from 'y-protocols/awareness';
import type * as Y from 'yjs';

const newId = () => nanoid(10);

/**
 * Binds the editor to a shared Yjs text: local edits go into it, the others' edits come out of it.
 * Plate's own `YjsPlugin` does the same but brings its own WebSocket providers; the transport here is
 * `CollabClient` (plain HTTPS), so only the binding is used. It must extend the editor while Plate
 * builds it (`extendEditor`), or Plate's transforms would go around it.
 *
 * Our caret goes into the awareness as `cursor`; the others' name and colour (`user`) are set from
 * what the server says about them, never from what they send. Undo takes back only our own edits.
 *
 * Blocks are dragged by their id, so each needs its own: a block split off (Enter) would keep the
 * id of the one it came from. It gets a new one here, before the change reaches the others.
 */
export function collabPlugin(sharedRoot: Y.XmlText, awareness: Awareness) {
  return createSlatePlugin({
    key: 'collab',
    extendEditor: ({ editor }) => {
      const bound = withTYHistory(
        withTCursors(
          withTYjs(editor, sharedRoot, { autoConnect: false }),
          awareness,
          { cursorStateField: 'cursor', cursorDataField: 'user', data: {} },
        ),
      );
      // The Slate editor underneath (Plate's typing hides `apply` behind its transforms).
      const raw = bound as unknown as { apply: (op: Operation) => void };
      const apply = raw.apply.bind(raw);
      raw.apply = (op) => {
        if (
          op.type === 'split_node' &&
          typeof (op.properties as { id?: unknown }).id === 'string'
        )
          op = { ...op, properties: { ...op.properties, id: newId() } };
        apply(op);
      };
      return bound;
    },
  });
}

/**
 * Gives every block an id of its own: stored documents have none, and older edits may have left
 * two blocks with the same one. Run once the editor holds the shared document.
 */
export function ensureBlockIds(editor: SlateEditor) {
  const seen = new Set<string>();
  const fix = [
    ...editor.api.nodes({
      at: [],
      match: (n) => ElementApi.isElement(n) && editor.api.isBlock(n),
    }),
  ].filter(([n]) => {
    const id = (n as { id?: unknown }).id;
    if (typeof id !== 'string' || seen.has(id)) return true;
    seen.add(id);
    return false;
  });
  editor.tf.withoutNormalizing(() => {
    for (const [, path] of fix)
      editor.tf.setNodes({ id: newId() }, { at: path });
  });
}
