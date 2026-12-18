'use client';

import { useTranslations } from 'next-intl';
import { KEYS } from 'platejs';
import { Plate, usePlateEditor, type PlateEditor } from 'platejs/react';
import { LinkPlugin } from '@platejs/link/react';
import { useEffect, useRef, type KeyboardEvent, type ReactNode } from 'react';
import { cleanDoc, toDoc, type Doc } from '../../lib/rich';
import type { People } from '../../lib/people';
import { editorPlugins } from '../editor/editor-kit';
import { MediaProvider, useFileDrop } from '../editor/media';
import { PeopleProvider } from '../editor/people-context';
import { TooltipProvider } from '../editor/plate/base/tooltip';
import { Editor, EditorContainer } from '../editor/plate/ui/editor';
import { FixedToolbar } from '../editor/plate/ui/fixed-toolbar';
import {
  FixedToolbarButtons,
  type UploadImage,
} from '../editor/toolbar-buttons';
import { AiWriting } from './ai-writing';
import { pageTextClass } from './rich-view';

export type { UploadImage } from '../editor/toolbar-buttons';

const NO_PEOPLE: People = () => [];

/** The frame of an editor: quiet border, soft ring while typing in it. */
export const editorFrameClass =
  'rounded-field border border-field-border bg-field shadow-field transition-[border-color,box-shadow] focus-within:border-field-border-focus focus-within:ring-2 focus-within:ring-focus';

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
  autoFocus,
  compact,
  onSubmit,
  onBlur,
  status,
  placeholder,
}: {
  editor: PlateEditor;
  label: string;
  page?: boolean;
  /** Undo/redo buttons: only for an editor with its own history (not a shared document). */
  history: boolean;
  uploadImage?: UploadImage;
  people?: People;
  testId?: string;
  autoFocus?: boolean;
  compact?: boolean;
  onSubmit?: () => void;
  onBlur?: () => void;
  /** Shown at the end of a page's toolbar: who else is editing, and whether it is saved. */
  status?: ReactNode;
  /** The hint in an empty small editor, shown before it is clicked too (a page hints per block). */
  placeholder?: string;
}) {
  // Escape belongs to the editor's own popup while one is open (link bar, `@`/`/` list, a menu):
  // the dialog around the editor (an issue) must not take it first and close, with the draft.
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== 'Escape') return;
    const target = e.target as HTMLElement;
    const link = editor.getOptions(LinkPlugin);
    if (link.mode) {
      // Plate closes its link bar from a listener on the document, which this key no longer reaches.
      e.stopPropagation();
      editor.getApi(LinkPlugin).floatingLink.hide();
      editor.tf.focus();
    } else if (
      !e.currentTarget.contains(target) || // from a menu in a portal; it closed itself
      target.closest('[role="combobox"]') // the `@`/`/` list closes itself
    ) {
      e.stopPropagation();
    }
  };
  // Ctrl/⌘+Enter sends, before the editor turns it into a new line. Inside a code block it keeps
  // its meaning there (leave the block), so a second press sends.
  const onKeyDownCapture = (e: KeyboardEvent<HTMLDivElement>) => {
    if (!onSubmit || e.key !== 'Enter' || !(e.ctrlKey || e.metaKey)) return;
    if (e.shiftKey || e.repeat) return;
    if (editor.api.some({ match: { type: editor.getType(KEYS.codeBlock) } }))
      return;
    e.preventDefault();
    e.stopPropagation();
    onSubmit();
  };
  const fileDrop = useFileDrop(uploadImage);
  const buttons = (
    <FixedToolbarButtons
      history={history}
      compact={compact}
      uploadImage={uploadImage}
      extra={
        <AiWriting
          editor={editor}
          kind={page ? 'page' : compact ? 'comment' : 'issue'}
        />
      }
    />
  );
  return (
    <PeopleProvider value={people ?? NO_PEOPLE}>
      <MediaProvider upload={uploadImage}>
        <TooltipProvider delayDuration={400}>
          {page ? (
            // A page is written where it is read: no frame, the text where the read view has it, the
            // bar pinned to the top of the window while scrolling, drag handles in the left margin.
            // oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- only keeps Escape from inner popups
            <div
              className="relative"
              data-testid={testId}
              onKeyDown={onKeyDown}
            >
              <FixedToolbar className="ed-dock top-2 -mx-2 mb-3 w-auto items-center px-1.5 py-1 supports-backdrop-blur:bg-transparent">
                {buttons}
                {status && (
                  <div className="ml-auto flex shrink-0 items-center gap-2 pr-1 pl-3">
                    {status}
                  </div>
                )}
              </FixedToolbar>
              <EditorContainer
                variant="none"
                className="relative overflow-visible"
              >
                <Editor
                  variant="none"
                  aria-label={label}
                  onBlur={onBlur}
                  {...fileDrop}
                  // Visible overflow: the drag handles sit in the margin left of the text.
                  className={`rich-prose min-h-[40vh] overflow-x-visible px-0 pt-3 pb-32 ${pageTextClass}`}
                />
              </EditorContainer>
            </div>
          ) : (
            // oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- only keeps Escape from inner popups
            <div
              className={`${editorFrameClass} overflow-hidden`}
              data-testid={testId}
              onKeyDown={onKeyDown}
              onKeyDownCapture={onKeyDownCapture}
            >
              <FixedToolbar className="static rounded-none border-separator bg-transparent px-1.5 py-1">
                {buttons}
              </FixedToolbar>
              <EditorContainer
                variant="none"
                className="relative max-h-[60vh] overflow-y-auto"
              >
                <Editor
                  variant="none"
                  aria-label={label}
                  onBlur={onBlur}
                  {...fileDrop}
                  placeholder={placeholder}
                  // oxlint-disable-next-line jsx-a11y/no-autofocus -- only when the reader asked to write
                  autoFocus={autoFocus}
                  className="rich-prose min-h-24 px-4 py-3"
                />
              </EditorContainer>
            </div>
          )}
        </TooltipProvider>
      </MediaProvider>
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
  autoFocus,
  compact,
  onSubmit,
}: {
  label: string;
  value: unknown;
  onChange: (doc: Doc) => void;
  testId?: string;
  /** Offers these people after `@`. */
  people?: People;
  uploadImage?: UploadImage;
  /** The cursor starts in the field: for one that was just asked for. */
  autoFocus?: boolean;
  /** A short toolbar, the rest behind "more": for comments. */
  compact?: boolean;
  /** Ctrl/⌘+Enter in the text. */
  onSubmit?: () => void;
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
        // oxlint-disable-next-line jsx-a11y/no-autofocus -- passed on to the field
        autoFocus={autoFocus}
        compact={compact}
        onSubmit={onSubmit}
        placeholder={people ? t('placeholderMention') : t('placeholder')}
      />
    </Plate>
  );
}
