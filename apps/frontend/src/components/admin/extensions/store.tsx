'use client';

import { Button, Chip } from '@heroui/react';
import { ChevronLeft, ChevronRight, ExternalLink, X } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { Fragment, useEffect, useRef, useState } from 'react';
import { apiFetchBlob } from '../../../api/blob';
import type { ListingOut } from '../../../api/generated/model';
import {
  isSensitiveScope,
  packageSize,
  pickText,
  scopeKey,
  textBlocks,
} from '../../../lib/extensions';
import { formatDate } from '../../../lib/format';

/**
 * A picture from work's own address, which needs the person's sign-in, so it cannot be an `<img src>`:
 * it is fetched with the token and shown from memory. `null` while it loads or if there is none.
 */
export function useImage(url: string | null): string | null {
  const [shown, setShown] = useState<{ url: string; object: string } | null>(
    null,
  );
  useEffect(() => {
    if (!url) return;
    let live = true;
    let object: string | null = null;
    apiFetchBlob(url)
      .then((blob) => {
        if (!live) return;
        object = URL.createObjectURL(blob);
        setShown({ url, object });
      })
      .catch(() => undefined);
    return () => {
      live = false;
      if (object) URL.revokeObjectURL(object);
    };
  }, [url]);
  return shown && shown.url === url ? shown.object : null;
}

const TINTS = [
  'bg-accent-soft text-accent',
  'bg-success/15 text-success',
  'bg-warning/15 text-warning',
  'bg-danger/15 text-danger',
];

/** The icon of an app. Without one (or while it loads) its first letter on a tint that is the app's own. */
export function AppIcon({
  url,
  name,
  size = 48,
}: {
  url: string | null;
  name: string;
  size?: number;
}) {
  const src = useImage(url);
  const tint =
    TINTS[[...name].reduce((n, c) => n + c.charCodeAt(0), 0) % TINTS.length];
  return src ? (
    // eslint-disable-next-line @next/next/no-img-element
    <img
      src={src}
      alt=""
      width={size}
      height={size}
      style={{ width: size, height: size }}
      className="shrink-0 rounded-[22%] object-cover"
    />
  ) : (
    <span
      aria-hidden
      style={{ width: size, height: size, fontSize: size * 0.45 }}
      className={`flex shrink-0 items-center justify-center rounded-[22%] font-semibold ${tint}`}
    >
      {[...name][0]?.toUpperCase() ?? '?'}
    </span>
  );
}

/**
 * Paragraphs, and lines that start with "- " as a list. Nothing else: no markup, no links, and it is
 * all text to React, so what a package or repository wrote cannot become something that runs.
 */
export function RichText({ text }: { text: string }) {
  return (
    <div className="flex flex-col gap-3 text-sm text-foreground">
      {textBlocks(text).map((b, i) =>
        b.kind === 'list' ? (
          <ul key={i} className="list-disc pl-5">
            {b.lines.map((l, j) => (
              <li key={j}>{l}</li>
            ))}
          </ul>
        ) : (
          <p key={i} className="whitespace-pre-line">
            {b.lines.join('\n')}
          </p>
        ),
      )}
    </div>
  );
}

function Shot({
  url,
  alt,
  onOpen,
  big,
}: {
  url: string;
  alt: string;
  onOpen?: () => void;
  big?: boolean;
}) {
  const src = useImage(url);
  if (!src)
    return (
      <span
        className={`flex shrink-0 animate-pulse items-center justify-center rounded-xl bg-default ${
          big ? 'h-[70vh] w-[min(90vw,60rem)]' : 'h-44 w-72'
        }`}
        aria-hidden
      />
    );
  // eslint-disable-next-line @next/next/no-img-element
  const img = (
    // eslint-disable-next-line @next/next/no-img-element
    <img
      src={src}
      alt={alt}
      className={
        big
          ? 'max-h-[80vh] max-w-[90vw] rounded-xl object-contain'
          : 'h-44 w-auto max-w-none rounded-xl border border-separator object-cover'
      }
    />
  );
  return onOpen ? (
    <button
      type="button"
      onClick={onOpen}
      className="shrink-0 rounded-xl focus-visible:outline-2 focus-visible:outline-accent"
    >
      {img}
    </button>
  ) : (
    img
  );
}

/** The pictures of an app in a row to scroll, each opening large, with arrows and Esc. */
export function Gallery({ urls, alts }: { urls: string[]; alts: string[] }) {
  const t = useTranslations('extensions.store');
  const [open, setOpen] = useState<number | null>(null);
  const lightbox = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (open === null) return;
    // A native modal dialog: focus stays inside it, and Esc closes it.
    if (lightbox.current && !lightbox.current.open)
      lightbox.current.showModal();
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(null);
      if (e.key === 'ArrowRight')
        setOpen((n) => (n === null ? n : (n + 1) % urls.length));
      if (e.key === 'ArrowLeft')
        setOpen((n) => (n === null ? n : (n + urls.length - 1) % urls.length));
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [open, urls.length]);
  if (urls.length === 0) return null;
  return (
    <>
      <ul
        className="-mx-1 flex gap-3 overflow-x-auto px-1 pb-2"
        data-testid="store-gallery"
        aria-label={t('pictures')}
      >
        {urls.map((u, i) => (
          <li key={u} className="shrink-0">
            <Shot url={u} alt={alts[i] ?? ''} onOpen={() => setOpen(i)} />
          </li>
        ))}
      </ul>
      {open !== null && (
        <dialog
          ref={lightbox}
          aria-label={alts[open] || t('pictures')}
          className="fixed inset-0 m-0 h-full max-h-none w-full max-w-none flex-col items-center justify-center gap-3 bg-black/80 p-4 open:flex"
          onClose={() => setOpen(null)}
          data-testid="store-lightbox"
        >
          <div className="flex items-center gap-3">
            {urls.length > 1 && (
              <Button
                isIconOnly
                variant="tertiary"
                aria-label={t('previous')}
                onPress={() => setOpen((open + urls.length - 1) % urls.length)}
              >
                <ChevronLeft size={18} />
              </Button>
            )}
            <Shot url={urls[open]} alt={alts[open] ?? ''} big />
            {urls.length > 1 && (
              <Button
                isIconOnly
                variant="tertiary"
                aria-label={t('next')}
                onPress={() => setOpen((open + 1) % urls.length)}
              >
                <ChevronRight size={18} />
              </Button>
            )}
          </div>
          {alts[open] && (
            <p className="max-w-xl text-center text-sm text-white">
              {alts[open]}
            </p>
          )}
          <Button
            isIconOnly
            variant="tertiary"
            aria-label={t('close')}
            className="absolute right-4 top-4"
            onPress={() => setOpen(null)}
          >
            <X size={18} />
          </Button>
        </dialog>
      )}
    </>
  );
}

function Fact({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-xs uppercase tracking-wide text-muted">{label}</dt>
      <dd className="text-sm text-foreground">{children}</dd>
    </div>
  );
}

function Link({ href, children }: { href: string; children: React.ReactNode }) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noopener noreferrer nofollow"
      className="inline-flex items-center gap-1 text-accent hover:underline"
    >
      {children}
      <ExternalLink size={12} />
    </a>
  );
}

/**
 * What the app says about itself: its pictures, a longer description, what is new, and the facts. The
 * same for an app on offer (from the repository) and an installed one (from its signed package).
 */
export function ListingView({
  listing,
  mediaUrl,
}: {
  listing: ListingOut;
  /** The address of the picture `icon`, `shot-0`, ... of this app. */
  mediaUrl: (name: string) => string;
}) {
  const t = useTranslations('extensions.store');
  const ts = useTranslations('extensions');
  const locale = useLocale();
  const shots = listing.screenshots;
  const details = listing.details ? pickText(listing.details, locale) : '';
  const latest = listing.releases.find((r) => r.changelog) ?? null;
  return (
    <div className="flex flex-col gap-5" data-testid="store-listing">
      <Gallery
        urls={shots.map((_, i) => mediaUrl(`shot-${i}`))}
        alts={shots.map((s) => pickText(s.alt, locale))}
      />
      <p className="text-sm text-foreground">
        {pickText(listing.summary, locale)}
      </p>
      {details && (
        <section aria-label={t('about')}>
          <h3 className="mb-2 text-sm font-semibold text-foreground">
            {t('about')}
          </h3>
          <RichText text={details} />
        </section>
      )}
      {latest && (
        <section aria-label={t('whatsNew')}>
          <h3 className="mb-1 text-sm font-semibold text-foreground">
            {t('whatsNew')}{' '}
            <span className="font-normal text-muted">
              {latest.version} · {formatDate(latest.published, locale)}
            </span>
          </h3>
          <RichText text={latest.changelog ?? ''} />
        </section>
      )}
      {listing.scopes.length > 0 && (
        <section aria-label={t('permissions')}>
          <h3 className="mb-2 text-sm font-semibold text-foreground">
            {t('permissions')}
          </h3>
          <div className="flex flex-wrap gap-2">
            {listing.scopes.map((s) => (
              <Chip
                key={s}
                size="sm"
                variant="soft"
                color={isSensitiveScope(s) ? 'warning' : 'default'}
              >
                <Chip.Label>{ts(`scope.${scopeKey(s)}`)}</Chip.Label>
              </Chip>
            ))}
          </div>
          <p className="mt-1 text-xs text-muted">{t('permissionsHelp')}</p>
        </section>
      )}
      <section aria-label={t('information')}>
        <h3 className="mb-2 text-sm font-semibold text-foreground">
          {t('information')}
        </h3>
        <dl className="grid grid-cols-2 gap-x-6 gap-y-3 sm:grid-cols-3">
          {listing.publisher && (
            <Fact label={t('publisher')}>
              {listing.publisher_url ? (
                <Link href={listing.publisher_url}>{listing.publisher}</Link>
              ) : (
                listing.publisher
              )}
            </Fact>
          )}
          {listing.version && (
            <Fact label={t('version')}>{listing.version}</Fact>
          )}
          {listing.license && (
            <Fact label={t('license')}>{listing.license}</Fact>
          )}
          {listing.releases[0] && (
            <Fact label={t('size')}>
              {packageSize(listing.releases[0].size)}
            </Fact>
          )}
          {listing.categories.length > 0 && (
            <Fact label={t('categories')}>{listing.categories.join(', ')}</Fact>
          )}
          {[
            ['homepage', listing.homepage],
            ['support', listing.support],
            ['privacy', listing.privacy],
            ['source', listing.source],
          ].map(([k, v]) =>
            v ? (
              <Fragment key={k}>
                <Fact label={t(k as 'homepage')}>
                  <Link href={v}>{t('open')}</Link>
                </Fact>
              </Fragment>
            ) : null,
          )}
        </dl>
      </section>
    </div>
  );
}
