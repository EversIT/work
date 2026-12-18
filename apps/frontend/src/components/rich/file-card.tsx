'use client';

import { Button, toast } from '@heroui/react';
import { Download, ExternalLink, FileText } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { apiFetchBlob } from '../../api/blob';
import { downloadFile } from '../cards/files';

const size = (bytes: number) =>
  bytes < 1024 * 1024
    ? `${Math.max(1, Math.round(bytes / 1024))} KB`
    : `${(bytes / 1024 / 1024).toFixed(1)} MB`;

/**
 * A file in a text or below a page: what it is and how big, to open (PDF) or download. So a reader
 * sees that there is more than the words.
 */
export function FileCard({
  fileId,
  name,
  contentType,
  bytes,
}: {
  fileId: unknown;
  name: unknown;
  contentType?: unknown;
  bytes?: unknown;
}) {
  const t = useTranslations('editor');
  const id = typeof fileId === 'string' ? fileId : '';
  const label = typeof name === 'string' && name ? name : t('file');
  const pdf = contentType === 'application/pdf' || /\.pdf$/i.test(label);
  const kind = /\.([a-z0-9]{1,8})$/i.exec(label)?.[1].toUpperCase();
  const meta = [kind, typeof bytes === 'number' ? size(bytes) : null]
    .filter(Boolean)
    .join(' · ');

  const fail = () => toast.danger(t('fileFailed', { name: label }));
  const download = () => void downloadFile(id, label).catch(fail);
  /** A PDF opens in a new tab; the tab must be opened by the click itself. */
  const open = () => {
    if (!pdf) return download();
    const tab = window.open('', '_blank');
    if (!tab) return download();
    tab.opener = null;
    apiFetchBlob(`/api/v1/files/${id}`)
      .then((blob) => {
        // Only ever shown as a PDF, whatever the stored type says.
        const url = URL.createObjectURL(
          new Blob([blob], { type: 'application/pdf' }),
        );
        tab.location.href = url;
        setTimeout(() => URL.revokeObjectURL(url), 60_000);
      })
      .catch(() => {
        tab.close();
        fail();
      });
  };

  return (
    <div
      className="not-prose my-1 flex max-w-md items-center gap-3 rounded-xl border border-separator bg-surface p-2.5"
      data-testid="rich-file"
    >
      <span
        className={`flex size-10 shrink-0 items-center justify-center rounded-lg ${pdf ? 'bg-danger-soft text-danger' : 'bg-default text-muted'}`}
      >
        <FileText size={20} />
      </span>
      <button
        type="button"
        onClick={open}
        className="min-w-0 flex-1 text-left"
        title={label}
      >
        <span className="block truncate text-sm font-medium text-foreground">
          {label}
        </span>
        <span className="block text-xs text-muted">{meta}</span>
      </button>
      {pdf && (
        <Button
          isIconOnly
          size="sm"
          variant="ghost"
          aria-label={t('openFile', { name: label })}
          onPress={open}
        >
          <ExternalLink size={16} />
        </Button>
      )}
      <Button
        isIconOnly
        size="sm"
        variant="ghost"
        aria-label={t('downloadFile', { name: label })}
        onPress={download}
      >
        <Download size={16} />
      </Button>
    </div>
  );
}
