'use client';

import type { Editor, JSONContent } from '@tiptap/core';
import { EditorContent, useEditor, useEditorState } from '@tiptap/react';
import {
  Bold,
  Code,
  Code2,
  Highlighter,
  ImagePlus,
  Italic,
  Link2,
  List,
  ListChecks,
  ListOrdered,
  Quote,
  Redo2,
  Strikethrough,
  Undo2,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useRef, useState } from 'react';
import { PANEL_KINDS, safeHref, toDoc, type PanelKind } from '../../lib/rich';
import { richExtensions } from './extensions';
import type { People } from './mention-suggest';

/** Stores an image the person picked and says which file it became (`null`: it failed). */
export type UploadImage = (
  file: File,
) => Promise<{ id: string; name: string } | null>;
import { AiWriting } from './ai-writing';

const LANGUAGES = [
  'plaintext',
  'bash',
  'css',
  'go',
  'html',
  'java',
  'javascript',
  'json',
  'python',
  'rust',
  'sql',
  'typescript',
  'yaml',
];

/**
 * Formatting bar of an editor, laid out like Jira's: text style, emphasis, lists, link and
 * insert actions, then undo/redo. Pure chrome: the editor itself decides what is allowed.
 */
export function Toolbar({
  editor,
  history,
  uploadImage,
}: {
  editor: Editor;
  history: boolean;
  /** Offers "insert image" when given. */
  uploadImage?: UploadImage;
}) {
  const t = useTranslations('rich');
  const fileInput = useRef<HTMLInputElement>(null);
  const [uploading, setUploading] = useState(false);
  const pickImage = async (file: File | undefined) => {
    if (!file || !uploadImage) return;
    setUploading(true);
    try {
      const stored = await uploadImage(file);
      if (stored)
        editor
          .chain()
          .focus()
          .insertContent({
            type: 'image',
            attrs: { fileId: stored.id, alt: stored.name.slice(0, 1000) },
          })
          .run();
    } finally {
      setUploading(false);
      if (fileInput.current) fileInput.current.value = '';
    }
  };
  const active = useEditorState({
    editor,
    selector: (s) => ({
      bold: s.editor.isActive('bold'),
      italic: s.editor.isActive('italic'),
      strike: s.editor.isActive('strike'),
      code: s.editor.isActive('code'),
      heading: [1, 2, 3].find((level) =>
        s.editor.isActive('heading', { level }),
      ),
      bullet: s.editor.isActive('bulletList'),
      ordered: s.editor.isActive('orderedList'),
      quote: s.editor.isActive('blockquote'),
      codeBlock: s.editor.isActive('codeBlock'),
      language: String(
        s.editor.getAttributes('codeBlock').language ?? 'plaintext',
      ),
      link: s.editor.isActive('link'),
      highlight: s.editor.isActive('highlight'),
      task: s.editor.isActive('taskList'),
      table: s.editor.isActive('table'),
    }),
  });
  const chain = () => editor.chain().focus();
  const style = active.heading ? String(active.heading) : 'p';
  const setStyle = (v: string) => {
    if (v === 'p') chain().setParagraph().run();
    else
      chain()
        .setHeading({ level: Number(v) as 1 | 2 | 3 })
        .run();
  };
  const setLink = () => {
    if (active.link) return void chain().unsetLink().run();
    const href = safeHref(window.prompt(t('linkPrompt'), 'https://'));
    if (href) chain().extendMarkRange('link').setLink({ href }).run();
    else chain().run(); // give the focus back to the text either way
  };
  const insert = (what: string) => {
    if (what === 'table')
      chain().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run();
    else if (what.startsWith('panel:'))
      chain()
        .setPanel(what.slice(6) as PanelKind)
        .run();
    else if (what === 'expand') {
      const title = window.prompt(t('expandTitle'), '');
      if (title !== null) chain().setExpand(title.slice(0, 500)).run();
    } else if (what === 'status') {
      const text = window.prompt(t('statusPrompt'), '')?.trim();
      if (text) chain().insertStatus(text, 'blue').run();
    } else if (what === 'date')
      chain().insertDate(new Date().toISOString().slice(0, 10)).run();
  };
  const tableAction = (what: string) => {
    const c = chain();
    const run: Record<string, () => ReturnType<typeof chain>> = {
      addRow: () => c.addRowAfter(),
      addColumn: () => c.addColumnAfter(),
      deleteRow: () => c.deleteRow(),
      deleteColumn: () => c.deleteColumn(),
      toggleHeader: () => c.toggleHeaderRow(),
      delete: () => c.deleteTable(),
    };
    run[what]?.().run();
  };
  const selectClass =
    'h-7 rounded-md bg-transparent px-2 text-[0.8125rem] text-foreground transition-colors hover:bg-default focus:outline-none';
  return (
    // Pressing a button must not take the focus (and the selection) away from the text;
    // a select needs the mouse event to open.
    <div
      role="toolbar"
      aria-label={t('toolbar')}
      tabIndex={-1}
      onMouseDown={(e) => {
        if (!(e.target instanceof HTMLSelectElement)) e.preventDefault();
      }}
      className="flex flex-wrap items-center gap-0.5 border-b border-separator bg-surface/95 px-1.5 py-1 backdrop-blur"
    >
      <AiWriting editor={editor} />
      <select
        aria-label={t('textStyle')}
        data-testid="rich-style"
        value={style}
        onChange={(e) => setStyle(e.target.value)}
        className={`${selectClass} w-32`}
      >
        <option value="p">{t('normalText')}</option>
        <option value="1">{t('heading1')}</option>
        <option value="2">{t('heading2')}</option>
        <option value="3">{t('heading3')}</option>
      </select>
      <Divider />
      <ToolButton
        label={t('bold')}
        on={active.bold}
        onRun={() => chain().toggleBold().run()}
        testId="rich-bold"
      >
        <Bold size={16} />
      </ToolButton>
      <ToolButton
        label={t('italic')}
        on={active.italic}
        onRun={() => chain().toggleItalic().run()}
        testId="rich-italic"
      >
        <Italic size={16} />
      </ToolButton>
      <ToolButton
        label={t('strike')}
        on={active.strike}
        onRun={() => chain().toggleStrike().run()}
        testId="rich-strike"
      >
        <Strikethrough size={16} />
      </ToolButton>
      <ToolButton
        label={t('code')}
        on={active.code}
        onRun={() => chain().toggleCode().run()}
        testId="rich-code"
      >
        <Code size={16} />
      </ToolButton>
      <Divider />
      <ToolButton
        label={t('bulletList')}
        on={active.bullet}
        onRun={() => chain().toggleBulletList().run()}
        testId="rich-bullet"
      >
        <List size={16} />
      </ToolButton>
      <ToolButton
        label={t('orderedList')}
        on={active.ordered}
        onRun={() => chain().toggleOrderedList().run()}
        testId="rich-ordered"
      >
        <ListOrdered size={16} />
      </ToolButton>
      <ToolButton
        label={t('taskList')}
        on={active.task}
        onRun={() => chain().toggleTaskList().run()}
        testId="rich-task"
      >
        <ListChecks size={16} />
      </ToolButton>
      <ToolButton
        label={t('highlight')}
        on={active.highlight}
        onRun={() => chain().toggleHighlight({ color: '#fff3b0' }).run()}
        testId="rich-highlight"
      >
        <Highlighter size={16} />
      </ToolButton>
      <Divider />
      <ToolButton
        label={active.link ? t('unlink') : t('link')}
        on={active.link}
        onRun={setLink}
        testId="rich-link"
      >
        <Link2 size={16} />
      </ToolButton>
      <ToolButton
        label={t('quote')}
        on={active.quote}
        onRun={() => chain().toggleBlockquote().run()}
        testId="rich-quote"
      >
        <Quote size={16} />
      </ToolButton>
      <ToolButton
        label={t('codeBlock')}
        on={active.codeBlock}
        onRun={() => chain().toggleCodeBlock().run()}
        testId="rich-codeBlock"
      >
        <Code2 size={16} />
      </ToolButton>
      {active.codeBlock && (
        <select
          aria-label={t('language')}
          data-testid="rich-language"
          value={active.language}
          onChange={(e) =>
            chain()
              .updateAttributes('codeBlock', { language: e.target.value })
              .run()
          }
          className={selectClass}
        >
          {LANGUAGES.map((l) => (
            <option key={l} value={l}>
              {l}
            </option>
          ))}
        </select>
      )}
      {uploadImage && (
        <>
          <ToolButton
            label={t('image')}
            on={uploading}
            onRun={() => fileInput.current?.click()}
            testId="rich-image"
          >
            <ImagePlus size={16} />
          </ToolButton>
          <input
            ref={fileInput}
            type="file"
            accept="image/png,image/jpeg,image/gif,image/webp"
            hidden
            data-testid="rich-image-input"
            onChange={(e) => void pickImage(e.target.files?.[0])}
          />
        </>
      )}
      <Divider />
      {/* A select resets to its label after each choice: it is a menu of actions. */}
      <select
        aria-label={t('insert')}
        data-testid="rich-insert"
        value=""
        onChange={(e) => insert(e.target.value)}
        className={`${selectClass} w-28`}
      >
        <option value="" disabled>
          {t('insert')}
        </option>
        <option value="table">{t('table')}</option>
        {PANEL_KINDS.map((k) => (
          <option key={k} value={`panel:${k}`}>
            {t(`panels.${k}`)}
          </option>
        ))}
        <option value="expand">{t('expand')}</option>
        <option value="status">{t('status')}</option>
        <option value="date">{t('date')}</option>
      </select>
      {active.table && (
        <select
          aria-label={t('table')}
          data-testid="rich-table"
          value=""
          onChange={(e) => tableAction(e.target.value)}
          className={selectClass}
        >
          <option value="" disabled>
            {t('table')}
          </option>
          <option value="addRow">{t('tableAddRow')}</option>
          <option value="addColumn">{t('tableAddColumn')}</option>
          <option value="deleteRow">{t('tableDeleteRow')}</option>
          <option value="deleteColumn">{t('tableDeleteColumn')}</option>
          <option value="toggleHeader">{t('tableToggleHeader')}</option>
          <option value="delete">{t('tableDelete')}</option>
        </select>
      )}
      {history && (
        <>
          <Divider />
          <ToolButton
            label={t('undo')}
            on={false}
            onRun={() => editor.chain().focus().undo().run()}
          >
            <Undo2 size={16} />
          </ToolButton>
          <ToolButton
            label={t('redo')}
            on={false}
            onRun={() => editor.chain().focus().redo().run()}
          >
            <Redo2 size={16} />
          </ToolButton>
        </>
      )}
    </div>
  );
}

function Divider() {
  return <span aria-hidden className="mx-1 h-4 w-px bg-separator" />;
}

/**
 * A plain button: a UI-kit button moves the focus to itself on press, and the next keystroke would
 * then go nowhere instead of into the text. `mousedown` is cancelled so the editor keeps focus.
 */
function ToolButton({
  label,
  on,
  onRun,
  testId,
  children,
}: {
  label: string;
  on: boolean;
  onRun: () => void;
  testId?: string;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      aria-pressed={on}
      data-testid={testId}
      onMouseDown={(e) => e.preventDefault()}
      onClick={onRun}
      className={`flex size-7 items-center justify-center rounded-md transition-colors hover:bg-default hover:text-foreground ${on ? 'bg-default-hover text-foreground' : 'text-muted'}`}
    >
      {children}
    </button>
  );
}

/**
 * The scrolling box around the text. The text itself is styled by `.rich-prose` (`global.css`),
 * which the read-only view (`rich-view.tsx`) shares, so a saved document looks as it was written.
 */
export const editorClass =
  'min-h-24 max-h-[60vh] overflow-y-auto px-4 py-3 [&_.ProseMirror]:min-h-16 [&_.ProseMirror]:outline-none';

/** The frame of an editor: quiet border, soft ring while typing in it. */
export const editorFrameClass =
  'overflow-hidden rounded-lg border border-border bg-surface shadow-xs transition-[border-color,box-shadow] focus-within:border-accent focus-within:ring-3 focus-within:ring-accent/15';

/**
 * A rich-text input for values that are saved as a whole (comments, new issues). `onChange` gets
 * the document on every edit. For live shared editing of a saved field see `collab-field.tsx`.
 */
export function RichEditor({
  label,
  value,
  onChange,
  testId,
  people,
}: {
  label: string;
  value: unknown;
  onChange: (doc: JSONContent) => void;
  testId?: string;
  /** Offers these people after `@`. */
  people?: People;
}) {
  const t = useTranslations('rich');
  const editor = useEditor({
    extensions: richExtensions(false, {
      people,
      placeholder: people ? t('placeholderMention') : t('placeholder'),
    }),
    content: toDoc(value),
    immediatelyRender: false, // the page is rendered on the server first
    editorProps: {
      attributes: {
        'aria-label': label,
        role: 'textbox',
        'aria-multiline': 'true',
        class: 'rich-prose',
      },
    },
    onUpdate: ({ editor: e }) => onChange(e.getJSON()),
  });
  if (!editor)
    return (
      <div className="min-h-24 rounded-lg border border-border" aria-busy />
    );
  return (
    <div className={editorFrameClass} data-testid={testId}>
      <Toolbar editor={editor} history />
      <EditorContent editor={editor} className={editorClass} />
    </div>
  );
}
