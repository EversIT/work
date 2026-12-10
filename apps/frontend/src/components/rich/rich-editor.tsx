'use client';

import { useTranslations } from 'next-intl';
import { Plate, usePlateEditor, type PlateEditor } from 'platejs/react';
import { useEffect, useRef } from 'react';
import { cleanDoc, toDoc, type Doc } from '../../lib/rich';
import type { People } from '../../lib/people';
import { editorPlugins } from '../editor/editor-kit';
import { PeopleProvider } from '../editor/people-context';
import { TooltipProvider } from '../editor/plate/base/tooltip';
import { Editor, EditorContainer } from '../editor/plate/ui/editor';
import { FixedToolbar } from '../editor/plate/ui/fixed-toolbar';
import {
  FixedToolbarButtons,
  type UploadImage,
} from '../editor/toolbar-buttons';
import { AiWriting } from './ai-writing';

export type { UploadImage } from '../editor/toolbar-buttons';

const NO_PEOPLE: People = () => [];

/** The frame of an editor: quiet border, soft ring while typing in it. */
export const editorFrameClass =
  'rounded-lg border border-border bg-surface shadow-xs transition-[border-color,box-shadow] focus-within:border-accent focus-within:ring-3 focus-within:ring-accent/15';

/**
 * An editor inside its frame: the bar on top, the text below, the bar over selected text. Shared by
 * `RichEditor` and the live `CollabField`. `page` is the look of a wiki page: a tall text that
 * scrolls with the window, a bar that stays in reach, and drag handles in the margin.
 */
export function EditorFrame({
  editor,
  label,
  page = false,
  history,
  uploadImage,
  people,
  testId,
  onBlur,
}: {
  editor: PlateEditor;
  label: string;
  page?: boolean;
  /** Undo/redo buttons: only for an editor with its own history (not a shared document). */
  history: boolean;
  uploadImage?: UploadImage;
  people?: People;
  testId?: string;
  onBlur?: () => void;
}) {
  return (
    <PeopleProvider value={people ?? NO_PEOPLE}>
      <TooltipProvider delayDuration={400}>
        <div
          className={`${editorFrameClass} ${page ? '' : 'overflow-hidden'}`}
          data-testid={testId}
        >
          <FixedToolbar
            className={
              page
                ? 'rounded-t-lg bg-surface/95'
                : 'static rounded-t-lg bg-surface'
            }
          >
            <FixedToolbarButtons
              history={history}
              uploadImage={uploadImage}
              extra={<AiWriting editor={editor} />}
            />
          </FixedToolbar>
          <EditorContainer
            variant="none"
            className={
              page ? 'relative' : 'relative max-h-[60vh] overflow-y-auto'
            }
          >
            <Editor
              variant="none"
              aria-label={label}
              onBlur={onBlur}
              className={
                page
                  ? 'rich-prose min-h-[50vh] px-10 pt-6 pb-24 text-[0.95rem]'
                  : 'rich-prose min-h-24 px-4 py-3'
              }
            />
          </EditorContainer>
        </div>
      </TooltipProvider>
    </PeopleProvider>
  );
}

/**
 * A rich-text input for values that are saved as a whole (comments, new issues). `onChange` gets
 * the document on every edit, as the server accepts it. For live shared editing of a saved field
 * see `collab-field.tsx`.
 */
export function RichEditor({
  label,
  value,
  onChange,
  testId,
  people,
  uploadImage,
}: {
  label: string;
  value: unknown;
  onChange: (doc: Doc) => void;
  testId?: string;
  /** Offers these people after `@`. */
  people?: People;
  uploadImage?: UploadImage;
}) {
  const t = useTranslations('rich');
  const editor = usePlateEditor({
    plugins: editorPlugins({
      document: false,
      placeholder: people ? t('placeholderMention') : t('placeholder'),
    }),
    value: toDoc(value) as never,
  });
  // The parent passes a new function on every render; the editor keeps the latest.
  const onChangeRef = useRef(onChange);
  useEffect(() => {
    onChangeRef.current = onChange;
  });
  return (
    <Plate
      editor={editor}
      onValueChange={({ value: v }) =>
        onChangeRef.current(cleanDoc(v as unknown as Doc))
      }
    >
      <EditorFrame
        editor={editor}
        label={label}
        history
        people={people}
        uploadImage={uploadImage}
        testId={testId}
      />
    </Plate>
  );
}
