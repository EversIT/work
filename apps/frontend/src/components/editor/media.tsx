'use client';

import { toast } from '@heroui/react';
import { useTranslations } from 'next-intl';
import { KEYS, nanoid, type TRange } from 'platejs';
import { useEditorRef, type PlateEditor } from 'platejs/react';
import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
  type ClipboardEvent,
  type DragEvent,
  type ReactNode,
} from 'react';
import { apiFetchBlob } from '../../api/blob';
import { drawioUrl } from '../../lib/drawio';
import { INLINE_IMAGES, stampedName } from '../../lib/rich';
import { DrawioDialog } from './drawio-dialog';
import type { UploadImage } from './toolbar-buttons';

type Media = {
  upload?: UploadImage;
  /** Diagrams can be drawn here (files can be stored, and a draw.io editor is configured). */
  diagrams: boolean;
  /** Opens draw.io: on a diagram in the text (`at` its block id), or for a new one at the caret. */
  openDiagram: (
    target?: { id?: string; fileId: string } | { xml: string },
  ) => void;
};

const MediaContext = createContext<Media>({
  diagrams: false,
  openDiagram: () => {},
});

export function useMedia(): Media {
  return useContext(MediaContext);
}

/** The node an uploaded file becomes in the text. */
function imageNode(id: string, name: string, diagram = false) {
  return {
    id: nanoid(10),
    type: KEYS.img,
    fileId: id,
    alt: name.slice(0, 200),
    ...(diagram ? { diagram: true } : {}),
    children: [{ text: '' }],
  };
}

async function asDataUri(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

/** The card a file other than an image becomes in the text. */
export function fileNode(id: string, name: string, file: File) {
  return {
    id: nanoid(10),
    type: 'file',
    fileId: id,
    name: name.slice(0, 200),
    contentType: file.type.slice(0, 200),
    size: file.size,
    children: [{ text: '' }],
  };
}

/** Where a block with this id is now (the text may have changed meanwhile, by anyone). */
function pathOf(editor: PlateEditor, id: string | undefined) {
  if (!id) return undefined;
  return editor.api.node({
    at: [],
    match: (n) => (n as { id?: unknown }).id === id,
  })?.[1];
}

/**
 * Files and diagrams for the editor below: images dropped or pasted into the text are uploaded
 * and shown where they landed (other files are attached), and draw.io diagrams can be drawn and
 * opened again. Without `upload` the editor takes no files.
 */
export function MediaProvider({
  upload,
  children,
}: {
  upload?: UploadImage;
  children: ReactNode;
}) {
  const t = useTranslations('editor');
  const editor = useEditorRef();
  const [diagram, setDiagram] = useState<{
    png?: string;
    xml?: string;
    id?: string;
    at: TRange | null;
  } | null>(null);

  const openDiagram = useCallback<Media['openDiagram']>(
    (target) => {
      const at = editor.selection;
      if (!target) {
        setDiagram({ at });
        return;
      }
      if ('xml' in target) {
        setDiagram({ xml: target.xml, at });
        return;
      }
      apiFetchBlob(`/api/v1/files/${target.fileId}`)
        .then(asDataUri)
        .then((png) => setDiagram({ png, id: target.id, at }))
        .catch(() => toast.danger(t('diagramLoadFailed')));
    },
    [editor, t],
  );

  const saveDiagram = async (png: Blob) => {
    if (!upload || !diagram) throw new Error('no upload');
    // A diagram keeps its file name, so each save is a new version of the same attachment.
    const before = pathOf(editor, diagram.id);
    const alt = before
      ? (editor.api.node(before)?.[0] as { alt?: unknown } | undefined)?.alt
      : undefined;
    const name =
      typeof alt === 'string' && /^diagram-.+\.png$/.test(alt)
        ? alt
        : stampedName('diagram');
    const stored = await upload(new File([png], name, { type: 'image/png' }));
    if (!stored) throw new Error('upload failed');
    const path = pathOf(editor, diagram.id);
    if (path) {
      editor.tf.setNodes({ fileId: stored.id, alt: name }, { at: path });
    } else {
      // A new diagram goes where the caret was when draw.io was opened.
      if (diagram.at) editor.tf.select(diagram.at);
      const node = imageNode(stored.id, name, true);
      editor.tf.insertNodes(node, { select: true });
      // A later save in the same session (Ctrl+S, then more drawing) replaces this one.
      setDiagram((d) => (d ? { ...d, id: node.id } : d));
    }
  };

  const value = useMemo<Media>(
    () => ({ upload, diagrams: !!upload && !!drawioUrl(), openDiagram }),
    [upload, openDiagram],
  );
  return (
    <MediaContext.Provider value={value}>
      {children}
      {diagram && (
        <DrawioDialog
          png={diagram.png}
          xml={diagram.xml}
          onSave={saveDiagram}
          onClose={() => {
            setDiagram(null);
            // Once a diagram that was just put in is drawn: Slate cannot place the caret before.
            requestAnimationFrame(() => {
              try {
                editor.tf.focus();
              } catch {
                // the page is already gone
              }
            });
          }}
        />
      )}
    </MediaContext.Provider>
  );
}

/**
 * Dropping or pasting files into the text: they are uploaded and appear where they were dropped
 * (or at the caret when pasted), images as pictures and any other file as a card.
 */
export function useFileDrop(upload: UploadImage | undefined) {
  const t = useTranslations('editor');
  const editor = useEditorRef();

  const store = useCallback(
    async (files: File[], at: TRange | null | undefined) => {
      if (!upload) return;
      if (at) editor.tf.select(at);
      for (const file of files) {
        const name = file.name || 'image';
        const pending = toast(t('uploading', { name }), { timeout: 0 });
        try {
          const stored = await upload(file);
          if (!stored) throw new Error('upload failed');
          editor.tf.insertNodes(
            INLINE_IMAGES.has(file.type)
              ? imageNode(stored.id, stored.name)
              : fileNode(stored.id, stored.name, file),
            { select: true },
          );
        } catch {
          toast.danger(t('uploadFailed', { name }));
        } finally {
          toast.close(pending);
        }
      }
    },
    [editor, t, upload],
  );

  const onDrop = useCallback(
    (e: DragEvent) => {
      const files = Array.from(e.dataTransfer?.files ?? []);
      if (!upload || files.length === 0) return false;
      // Taken here: the issue or comment around the text must not store the files again.
      e.preventDefault();
      e.stopPropagation();
      void store(files, editor.api.findEventRange(e));
      return true;
    },
    [editor, store, upload],
  );

  const onPaste = useCallback(
    (e: ClipboardEvent) => {
      // A screenshot from the clipboard; text that comes with files (an office app) stays text.
      const files = Array.from(e.clipboardData?.files ?? []);
      if (
        !upload ||
        files.length === 0 ||
        e.clipboardData.getData('text/plain')
      )
        return false;
      e.preventDefault();
      void store(files, editor.selection);
      return true;
    },
    [editor, store, upload],
  );

  return upload ? { onDrop, onPaste } : {};
}
