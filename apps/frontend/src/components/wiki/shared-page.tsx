'use client';

import { Spinner } from '@heroui/react';
import { FileX } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useSearchParams } from 'next/navigation';
import { useReadSharedWikiPage } from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { Brand } from '../brand';
import { pageTextClass, RichView } from '../rich/rich-view';
import { EmptyState } from '../ui/page';

/** A page shared with a link: read-only, without the app around it, for people without an account. */
export function SharedPage() {
  const t = useTranslations('wiki');
  const locale = useLocale();
  const token = useSearchParams().get('token') ?? '';
  const query = useReadSharedWikiPage(token, {
    query: { enabled: token !== '', retry: false },
  });
  const page = body(query.data);

  return (
    <div className="min-h-screen bg-background" data-testid="shared-page">
      <header className="flex items-center gap-2 border-b border-border px-6 py-3">
        <Link href="/" className="flex items-center gap-2">
          <Brand />
        </Link>
      </header>
      <main className="mx-auto max-w-3xl px-6 py-10">
        {page ? (
          <article>
            <h1
              className="text-3xl font-semibold tracking-tight"
              data-testid="shared-title"
            >
              {page.title}
            </h1>
            <p className="mt-1 mb-8 text-sm text-muted">
              {t('sharedUpdated', {
                date: formatDate(page.updated_at, locale),
              })}
            </p>
            <RichView value={page.body} className={pageTextClass} />
          </article>
        ) : query.isLoading ? (
          <div className="flex justify-center py-20">
            <Spinner />
          </div>
        ) : (
          <EmptyState icon={FileX} title={t('sharedGone')} testId="shared-gone">
            {t('sharedGoneHint')}
          </EmptyState>
        )}
      </main>
    </div>
  );
}
