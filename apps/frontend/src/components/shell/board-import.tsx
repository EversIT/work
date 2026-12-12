'use client';

import {
  CheckCircle2,
  FileSpreadsheet,
  KanbanSquare,
  ListTodo,
  Columns3,
  Upload,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useRef, useState } from 'react';
import type { BoardImportBody } from '../../api/generated/model';
import {
  csvColumns,
  type CsvMapping,
  ImportFormatError,
  parseCsvBoard,
  parseJira,
  parseTodo,
  parseTrello,
  type SourceId,
} from '../../lib/import/sources';
import type { ImportedBoard } from '../../lib/import/types';
import { SimpleSelect } from '../ui/inputs';

const SOURCES: {
  id: SourceId;
  icon: React.ComponentType<{ size?: number }>;
  accept: string;
}[] = [
  { id: 'trello', icon: Columns3, accept: '.json,application/json' },
  { id: 'jira', icon: KanbanSquare, accept: '.csv,text/csv' },
  {
    id: 'todo',
    icon: ListTodo,
    accept: '.json,.csv,application/json,text/csv',
  },
  { id: 'csv', icon: FileSpreadsheet, accept: '.csv,.tsv,.txt,text/csv' },
];

/**
 * Bringing a board over while creating one: pick where it comes from, read how to get the
 * export there, drop the file, check what was found (and, for a spreadsheet, which column is
 * what). The board is made as usual; the issues follow.
 */
export function BoardImport({
  onBoard,
}: {
  /** What was read (or `null` while there is nothing usable), and a name suggestion. */
  onBoard: (board: ImportedBoard | null) => void;
}) {
  const t = useTranslations('boardImport');
  const [source, setSource] = useState<SourceId>('trello');
  const [file, setFile] = useState<{ name: string; text: string } | null>(null);
  const [board, setBoard] = useState<ImportedBoard | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [csv, setCsv] = useState<{
    headers: string[];
    mapping: CsvMapping;
  } | null>(null);
  const [over, setOver] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const spec = SOURCES.find((s) => s.id === source)!;

  const read = (
    src: SourceId,
    f: { name: string; text: string },
    mapping?: CsvMapping,
  ) => {
    setError(null);
    try {
      let b: ImportedBoard;
      if (src === 'trello') b = parseTrello(JSON.parse(f.text));
      else if (src === 'jira') b = parseJira(f.text);
      else if (src === 'todo') b = parseTodo(f.text);
      else {
        const cols = mapping
          ? { headers: csv?.headers ?? [], mapping }
          : csvColumns(f.text);
        setCsv(cols);
        b = parseCsvBoard(f.text, cols.mapping);
      }
      if (b.cards.length === 0) throw new ImportFormatError(src);
      setBoard(b);
      onBoard(b);
    } catch (e) {
      setBoard(null);
      onBoard(null);
      setError(
        e instanceof ImportFormatError || e instanceof SyntaxError
          ? t('wrongFile', { source: t(`source.${src}.name`) })
          : t('unreadable'),
      );
    }
  };
  const take = async (f: File | undefined) => {
    if (!f) return;
    const text = await f.text();
    const next = { name: f.name, text };
    setFile(next);
    read(source, next);
  };
  const counts = board && {
    cards: board.cards.length,
    statuses: board.statuses.length,
    checklists: board.cards.reduce((n, c) => n + c.checklists.length, 0),
    comments: board.cards.reduce((n, c) => n + c.comments.length, 0),
  };

  return (
    <div className="flex flex-col gap-3" data-testid="board-import">
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
        {SOURCES.map(({ id, icon: Icon }) => (
          <button
            key={id}
            type="button"
            onClick={() => {
              setSource(id);
              setCsv(null);
              if (file) read(id, file);
            }}
            aria-pressed={source === id}
            data-testid={`import-source-${id}`}
            className={`flex flex-col items-center gap-1.5 rounded-xl border p-3 text-xs font-medium transition-colors ${
              source === id
                ? 'border-accent bg-accent-soft text-foreground'
                : 'border-separator text-muted hover:border-accent/50 hover:text-foreground'
            }`}
          >
            <Icon size={20} />
            {t(`source.${id}.name`)}
          </button>
        ))}
      </div>

      <div className="rounded-lg bg-surface-secondary p-3 text-xs leading-relaxed text-muted">
        <p className="mb-1 font-semibold text-foreground">{t('howTo')}</p>
        <p className="whitespace-pre-line">{t(`source.${source}.howTo`)}</p>
      </div>

      <button
        type="button"
        onClick={() => input.current?.click()}
        onDragOver={(e) => {
          e.preventDefault();
          setOver(true);
        }}
        onDragLeave={() => setOver(false)}
        onDrop={(e) => {
          e.preventDefault();
          setOver(false);
          void take(e.dataTransfer.files[0]);
        }}
        data-testid="import-drop"
        className={`flex flex-col items-center gap-1 rounded-xl border-2 border-dashed px-4 py-5 text-sm transition-colors ${
          over
            ? 'border-accent bg-accent/5'
            : 'border-separator hover:border-accent/60'
        }`}
      >
        <Upload size={18} className="text-muted" />
        {file ? (
          <span className="font-medium">{file.name}</span>
        ) : (
          <span className="text-muted">{t('dropFile')}</span>
        )}
      </button>
      <input
        ref={input}
        type="file"
        accept={spec.accept}
        className="hidden"
        data-testid="import-file"
        onChange={(e) => {
          void take(e.target.files?.[0]);
          e.target.value = '';
        }}
      />

      {source === 'csv' && csv && file && (
        <div className="grid grid-cols-2 gap-2">
          {(['title', 'status', 'description', 'labels', 'due'] as const).map(
            (k) => (
              <SimpleSelect
                key={k}
                label={t(`column.${k}`)}
                value={csv.mapping[k] ?? '__none'}
                onChange={(v) => {
                  const mapping = {
                    ...csv.mapping,
                    [k]: v === '__none' ? undefined : (v ?? undefined),
                  } as CsvMapping;
                  setCsv({ ...csv, mapping });
                  read('csv', file, mapping);
                }}
                options={[
                  ...(k === 'title'
                    ? []
                    : [{ value: '__none', label: t('column.none') }]),
                  ...csv.headers.map((h) => ({ value: h, label: h })),
                ]}
              />
            ),
          )}
        </div>
      )}

      {error && (
        <p className="text-sm text-danger" role="alert">
          {error}
        </p>
      )}
      {counts && (
        <div
          className="flex items-start gap-2 rounded-lg border border-success/40 bg-success-soft p-3 text-sm"
          data-testid="import-summary"
        >
          <CheckCircle2 size={16} className="mt-0.5 shrink-0 text-success" />
          <div>
            <p className="font-medium">{t('found', counts)}</p>
            <p className="text-xs text-muted">
              {t('statusList', {
                names: board.statuses.map((s) => s.name).join(', '),
              })}
            </p>
          </div>
        </div>
      )}
    </div>
  );
}

/** What was read, in the shape the server takes: texts become rich text on the way. */
export async function toImportBody(
  board: ImportedBoard,
  /** The board was just made for this: its statuses become those of the export. */
  fresh = false,
): Promise<BoardImportBody> {
  // The editor (for reading Markdown) loads only when something is brought over.
  const { markdownToDoc } = await import('../editor/markdown');
  return {
    replace_statuses: fresh,
    statuses: board.statuses,
    cards: board.cards.map((c) => ({
      title: c.title,
      description: markdownToDoc(c.description),
      status: c.status ?? null,
      labels: c.labels,
      due_date: c.due_date ?? null,
      created_at: c.created_at ?? null,
      checklists: c.checklists.map((l) => ({
        title: l.title,
        items: l.items.map((i) => ({
          text: i.text,
          done: i.done,
          due_date: i.due_date ?? null,
        })),
      })),
      comments: c.comments.map((m) => ({
        author: m.author ?? null,
        content: markdownToDoc(m.text) ?? [],
        created_at: m.created_at ?? null,
      })),
    })),
  };
}
