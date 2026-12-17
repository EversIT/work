'use client';

import { Button, Spinner } from '@heroui/react';
import { Download, FileText, Paperclip } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useEffect, useState } from 'react';
import { apiFetchBlob } from '../../api/blob';
import {
  useGetListBySlug,
  useListBoardFiles,
} from '../../api/generated/lists/lists';
import { body } from '../../lib/api';
import {
  fileKind,
  filterFiles,
  formatSize,
  type FileKind,
} from '../../lib/board-files';
import { formatDate } from '../../lib/format';
import { routes } from '../../lib/routes';
import { downloadFile } from '../cards/files';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { SearchBox } from '../ui/inputs';
import { GlowPage } from '../ui/page';
import { Panel } from '../ui/settings';

const KINDS: (FileKind | 'all')[] = ['all', 'image', 'document', 'other'];

/** A small picture of an image file, fetched with the bearer token; a file icon otherwise. */
function Thumb({ id, type }: { id: string; type: string }) {
  const [url, setUrl] = useState<string | null>(null);
  const image = fileKind(type) === 'image';
  useEffect(() => {
    if (!image) return;
    let made: string | null = null;
    let gone = false;
    apiFetchBlob(`/api/v1/files/${id}`)
      .then((b) => {
        if (gone) return;
        made = URL.createObjectURL(b);
        setUrl(made);
      })
      .catch(() => {});
    return () => {
      gone = true;
      if (made) URL.revokeObjectURL(made);
    };
  }, [id, image]);
  return (
    <span className="flex size-11 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-default text-muted">
      {url ? (
        // eslint-disable-next-line @next/next/no-img-element
        <img src={url} alt="" className="size-full object-cover" />
      ) : (
        <FileText size={18} />
      )}
    </span>
  );
}

/**
 * Every file attached to an issue of this board in one place: find a screenshot or a spec without
 * knowing which issue it was on, and jump to that issue.
 */
export function FilesPage({
  workspaceId,
  slug,
}: {
  workspaceId: string;
  slug: string;
}) {
  const t = useTranslations('boardFiles');
  const locale = useLocale();
  const ctx = useWorkspaceCtx();
  const list = body(useGetListBySlug(workspaceId, slug).data);
  const q = useListBoardFiles(list?.id ?? '', { query: { enabled: !!list } });
  const files = body(q.data);
  const [kind, setKind] = useState<FileKind | 'all'>('all');
  const [text, setText] = useState('');
  const shown = files ? filterFiles(files, kind, text) : [];
  const total = (files ?? []).reduce((a, f) => a + f.size, 0);
  const wsKey = ctx.workspace?.key_prefix ?? '';
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-4xl flex-col gap-5 px-6 py-8 md:px-10"
        data-testid="files-page"
      >
        <header>
          <h1 className="text-2xl font-bold tracking-tight">{t('title')}</h1>
          <p className="mt-1 text-sm text-muted">
            {files
              ? t('summary', {
                  count: files.length,
                  size: formatSize(total, locale),
                })
              : t('intro')}
          </p>
        </header>
        {!files ? (
          <div className="flex justify-center py-16">
            <Spinner />
          </div>
        ) : files.length === 0 ? (
          <div
            className="flex flex-col items-center gap-2 rounded-xl border border-dashed border-separator py-14 text-center"
            data-testid="files-empty"
          >
            <Paperclip size={22} className="text-muted" />
            <p className="text-sm text-muted">{t('empty')}</p>
          </div>
        ) : (
          <>
            <div className="flex flex-wrap items-center gap-2">
              {KINDS.map((k) => (
                <Button
                  key={k}
                  size="sm"
                  variant={kind === k ? 'primary' : 'secondary'}
                  aria-pressed={kind === k}
                  onPress={() => setKind(k)}
                  data-testid={`files-kind-${k}`}
                >
                  {t(`kind.${k}`)}
                </Button>
              ))}
              <span className="flex-1" />
              <SearchBox
                label={t('search')}
                value={text}
                onChange={setText}
                testId="files-search"
                className="w-56"
              />
            </div>
            <Panel testId="files-list">
              {shown.length === 0 ? (
                <p className="px-5 py-8 text-center text-sm text-muted">
                  {t('noMatch')}
                </p>
              ) : (
                <ul className="divide-y divide-separator">
                  {shown.map((f) => (
                    <li
                      key={`${f.card_id}-${f.id}`}
                      className="flex items-center gap-3 px-5 py-3"
                      data-testid={`file-${f.name}`}
                    >
                      <Thumb id={f.id} type={f.content_type} />
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-sm font-medium">{f.name}</p>
                        <p className="truncate text-xs text-muted">
                          <Link
                            href={routes.issue(wsKey, f.key)}
                            className="font-medium hover:underline"
                          >
                            {f.key}
                          </Link>{' '}
                          {f.title} · {formatSize(f.size, locale)} ·{' '}
                          {formatDate(f.added_at, locale, true)}
                          {f.added_by ? ` · ${f.added_by}` : ''}
                        </p>
                      </div>
                      <Button
                        isIconOnly
                        variant="ghost"
                        size="sm"
                        aria-label={t('download')}
                        onPress={() => void downloadFile(f.id, f.name)}
                      >
                        <Download size={16} />
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
            </Panel>
          </>
        )}
      </div>
    </GlowPage>
  );
}
