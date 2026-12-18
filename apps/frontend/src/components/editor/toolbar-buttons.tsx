'use client';

import { toast } from '@heroui/react';
import {
  BaselineIcon,
  BoldIcon,
  Code2Icon,
  Ellipsis,
  HighlighterIcon,
  ImagePlusIcon,
  PaperclipIcon,
  ItalicIcon,
  PaintBucketIcon,
  Shapes,
  StrikethroughIcon,
  UnderlineIcon,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import { KEYS } from 'platejs';
import { useEditorReadOnly, useEditorRef } from 'platejs/react';
import { useRef, useState, type ReactNode } from 'react';

import { useMedia, fileNode } from './media';
import { AlignToolbarButton } from './plate/ui/align-toolbar-button';
import { FontColorToolbarButton } from './plate/ui/font-color-toolbar-button';
import {
  RedoToolbarButton,
  UndoToolbarButton,
} from './plate/ui/history-toolbar-button';
import { LinkToolbarButton } from './plate/ui/link-toolbar-button';
import {
  BulletedListToolbarButton,
  NumberedListToolbarButton,
  TodoListToolbarButton,
} from './plate/ui/list-toolbar-button';
import { MarkToolbarButton } from './plate/ui/mark-toolbar-button';
import { TableToolbarButton } from './plate/ui/table-toolbar-button';
import { ToolbarButton, ToolbarGroup } from './plate/ui/toolbar';
import { TurnIntoToolbarButton } from './plate/ui/turn-into-toolbar-button';

/** Stores an image the person picked and says which file it became (`null`: it failed). */
export type UploadImage = (
  file: File,
) => Promise<{ id: string; name: string } | null>;

function Marks() {
  const t = useTranslations('editor');
  return (
    <>
      <MarkToolbarButton
        nodeType={KEYS.bold}
        tooltip={`${t('bold')} (Ctrl+B)`}
        data-testid="rich-bold"
      >
        <BoldIcon />
      </MarkToolbarButton>
      <MarkToolbarButton
        nodeType={KEYS.italic}
        tooltip={`${t('italic')} (Ctrl+I)`}
        data-testid="rich-italic"
      >
        <ItalicIcon />
      </MarkToolbarButton>
      <MarkToolbarButton
        nodeType={KEYS.underline}
        tooltip={`${t('underline')} (Ctrl+U)`}
        data-testid="rich-underline"
      >
        <UnderlineIcon />
      </MarkToolbarButton>
      <MarkToolbarButton
        nodeType={KEYS.strikethrough}
        tooltip={t('strike')}
        data-testid="rich-strike"
      >
        <StrikethroughIcon />
      </MarkToolbarButton>
      <MarkToolbarButton
        nodeType={KEYS.code}
        tooltip={`${t('code')} (Ctrl+E)`}
        data-testid="rich-code"
      >
        <Code2Icon />
      </MarkToolbarButton>
    </>
  );
}

/** "Attach file": uploads it and puts its card below the cursor. */
function FileButton({ upload }: { upload: UploadImage }) {
  const t = useTranslations('editor');
  const editor = useEditorRef();
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  return (
    <>
      <ToolbarButton
        tooltip={t('attachFile')}
        disabled={busy}
        data-testid="rich-file-add"
        onClick={() => input.current?.click()}
      >
        <PaperclipIcon />
      </ToolbarButton>
      <input
        ref={input}
        type="file"
        className="hidden"
        data-testid="rich-file-input"
        onChange={async (e) => {
          const file = e.target.files?.[0];
          e.target.value = '';
          if (!file) return;
          setBusy(true);
          try {
            const stored = await upload(file);
            if (stored)
              editor.tf.insertNodes(fileNode(stored.id, stored.name, file), {
                select: true,
              });
          } catch {
            toast.danger(t('uploadFailed', { name: file.name }));
          } finally {
            setBusy(false);
          }
        }}
      />
    </>
  );
}

/** "Insert image": picks a file, uploads it and puts it below the cursor. */
function ImageButton({ upload }: { upload: UploadImage }) {
  const t = useTranslations('editor');
  const editor = useEditorRef();
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  return (
    <>
      <ToolbarButton
        tooltip={t('image')}
        disabled={busy}
        data-testid="rich-image"
        onClick={() => input.current?.click()}
      >
        <ImagePlusIcon />
      </ToolbarButton>
      <input
        ref={input}
        type="file"
        accept="image/png,image/jpeg,image/gif,image/webp"
        className="hidden"
        data-testid="rich-image-input"
        onChange={async (e) => {
          const file = e.target.files?.[0];
          e.target.value = '';
          if (!file) return;
          setBusy(true);
          try {
            const stored = await upload(file);
            if (stored)
              editor.tf.insertNodes(
                {
                  type: KEYS.img,
                  fileId: stored.id,
                  alt: stored.name.slice(0, 200),
                  children: [{ text: '' }],
                },
                { select: true },
              );
          } finally {
            setBusy(false);
          }
        }}
      />
    </>
  );
}

/** "Diagram": draws a new draw.io diagram at the cursor (where files can be stored). */
function DiagramButton() {
  const t = useTranslations('editor');
  const media = useMedia();
  if (!media.diagrams) return null;
  return (
    <ToolbarButton
      tooltip={t('slashDesc.drawio')}
      data-testid="rich-diagram"
      className="gap-1.5 px-2"
      onClick={() => media.openDiagram()}
    >
      <Shapes className="text-[#f08705]" />
      <span>{t('diagramShort')}</span>
    </ToolbarButton>
  );
}

/**
 * The bar above a long text (description, wiki page): text style, emphasis, colours, lists,
 * alignment, link, table and image; undo/redo when the history is our own (not a shared one).
 */
export function FixedToolbarButtons({
  history,
  uploadImage,
  extra,
  compact = false,
}: {
  history: boolean;
  /** Only what a comment usually needs; the rest opens with "more". */
  compact?: boolean;
  uploadImage?: UploadImage;
  /** More controls at the end (the AI writing menu). */
  extra?: ReactNode;
}) {
  const t = useTranslations('editor');
  const readOnly = useEditorReadOnly();
  const [all, setAll] = useState(false);
  if (readOnly) return null;
  const more = compact && (
    <ToolbarButton
      tooltip={t('moreTools')}
      pressed={all}
      data-testid="rich-more"
      onClick={() => setAll((v) => !v)}
    >
      <Ellipsis />
    </ToolbarButton>
  );
  if (compact && !all)
    return (
      <div className="flex w-full flex-wrap items-center">
        <ToolbarGroup>
          <MarkToolbarButton
            nodeType={KEYS.bold}
            tooltip={`${t('bold')} (Ctrl+B)`}
            data-testid="rich-bold"
          >
            <BoldIcon />
          </MarkToolbarButton>
          <MarkToolbarButton
            nodeType={KEYS.italic}
            tooltip={`${t('italic')} (Ctrl+I)`}
            data-testid="rich-italic"
          >
            <ItalicIcon />
          </MarkToolbarButton>
        </ToolbarGroup>
        <ToolbarGroup>
          <BulletedListToolbarButton />
          <NumberedListToolbarButton />
        </ToolbarGroup>
        <ToolbarGroup>
          <LinkToolbarButton />
          {uploadImage && <ImageButton upload={uploadImage} />}
          {uploadImage && <FileButton upload={uploadImage} />}
          {more}
        </ToolbarGroup>
        {extra && <ToolbarGroup>{extra}</ToolbarGroup>}
      </div>
    );
  return (
    <div className="flex w-full flex-wrap items-center">
      {history && (
        <ToolbarGroup>
          <UndoToolbarButton />
          <RedoToolbarButton />
        </ToolbarGroup>
      )}
      <ToolbarGroup>
        <TurnIntoToolbarButton />
      </ToolbarGroup>
      <ToolbarGroup>
        <Marks />
        <FontColorToolbarButton nodeType={KEYS.color} tooltip={t('textColor')}>
          <BaselineIcon />
        </FontColorToolbarButton>
        <FontColorToolbarButton
          nodeType={KEYS.backgroundColor}
          tooltip={t('backgroundColor')}
        >
          <PaintBucketIcon />
        </FontColorToolbarButton>
      </ToolbarGroup>
      <ToolbarGroup>
        <BulletedListToolbarButton />
        <NumberedListToolbarButton />
        <TodoListToolbarButton />
        <AlignToolbarButton />
      </ToolbarGroup>
      <ToolbarGroup>
        <LinkToolbarButton />
        <TableToolbarButton />
        {uploadImage && <ImageButton upload={uploadImage} />}
        {uploadImage && <FileButton upload={uploadImage} />}
        <DiagramButton />
      </ToolbarGroup>
      {extra && <ToolbarGroup>{extra}</ToolbarGroup>}
      {more}
    </div>
  );
}

/** What appears over selected text: emphasis, highlight and link. */
export function FloatingToolbarButtons() {
  const t = useTranslations('editor');
  const readOnly = useEditorReadOnly();
  if (readOnly) return null;
  return (
    <>
      <ToolbarGroup>
        <TurnIntoToolbarButton />
      </ToolbarGroup>
      <ToolbarGroup>
        <Marks />
        <MarkToolbarButton nodeType={KEYS.highlight} tooltip={t('highlight')}>
          <HighlighterIcon />
        </MarkToolbarButton>
        <LinkToolbarButton />
      </ToolbarGroup>
    </>
  );
}
