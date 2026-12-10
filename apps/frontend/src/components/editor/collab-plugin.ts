import { withTCursors, withTYHistory, withTYjs } from '@platejs/yjs';
import { createSlatePlugin } from 'platejs';
import type { Awareness } from 'y-protocols/awareness';
import type * as Y from 'yjs';

/**
 * Binds the editor to a shared Yjs text: local edits go into it, the others' edits come out of it.
 * Plate's own `YjsPlugin` does the same but brings its own WebSocket providers; the transport here is
 * `CollabClient` (plain HTTPS), so only the binding is used. It must extend the editor while Plate
 * builds it (`extendEditor`), or Plate's transforms would go around it.
 *
 * Our caret goes into the awareness as `cursor`; the others' name and colour (`user`) are set from
 * what the server says about them, never from what they send. Undo takes back only our own edits.
 */
export function collabPlugin(sharedRoot: Y.XmlText, awareness: Awareness) {
  return createSlatePlugin({
    key: 'collab',
    extendEditor: ({ editor }) =>
      withTYHistory(
        withTCursors(
          withTYjs(editor, sharedRoot, { autoConnect: false }),
          awareness,
          { cursorStateField: 'cursor', cursorDataField: 'user', data: {} },
        ),
      ),
  });
}
