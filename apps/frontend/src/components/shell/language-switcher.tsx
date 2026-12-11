'use client';

import { useLocale, useTranslations } from 'next-intl';
import { useRouter } from 'next/navigation';
import { SimpleSelect } from '../ui/inputs';

export const LOCALES = ['en', 'de'] as const;

/**
 * Stores the choice in the NEXT_LOCALE cookie (not in the URL) and re-renders in the new language.
 * The static demo has a build per language instead, and moves to the other one.
 */
export function LanguageSwitcher() {
  const t = useTranslations('settings');
  const locale = useLocale();
  const router = useRouter();
  return (
    <SimpleSelect
      label={t('language')}
      value={locale}
      testId="language-select"
      options={[
        { value: 'en', label: 'English' },
        { value: 'de', label: 'Deutsch' },
      ]}
      onChange={(v) => {
        if (!v || !(LOCALES as readonly string[]).includes(v)) return;
        // The static demo is built once per language: English at its root, the others below it.
        if (process.env.NEXT_PUBLIC_STATIC_EXPORT === '1') {
          const root = process.env.NEXT_PUBLIC_DEMO_ROOT ?? '';
          const base = process.env.NEXT_PUBLIC_BASE_PATH ?? '';
          const here = window.location.pathname.slice(base.length);
          window.location.assign(
            `${root}${v === 'en' ? '' : `/${v}`}${here}${window.location.search}`,
          );
          return;
        }
        const secure = window.location.protocol === 'https:' ? '; Secure' : '';
        document.cookie = `NEXT_LOCALE=${v}; Path=/; Max-Age=31536000; SameSite=Lax${secure}`;
        router.refresh();
      }}
    />
  );
}
