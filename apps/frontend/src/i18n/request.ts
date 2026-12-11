import { cookies, headers } from 'next/headers';
import { getRequestConfig } from 'next-intl/server';
import {
  DEFAULT_LOCALE,
  isLocale,
  LOCALE_COOKIE,
  type Locale,
} from './routing';

/** Cookie first, then the best Accept-Language match, then the default. */
async function detectLocale(): Promise<Locale> {
  const fromCookie = (await cookies()).get(LOCALE_COOKIE)?.value;
  if (isLocale(fromCookie)) return fromCookie;
  const accept = (await headers()).get('accept-language') ?? '';
  for (const part of accept.split(',')) {
    const tag = part.split(';')[0].trim().toLowerCase().split('-')[0];
    if (isLocale(tag)) return tag;
  }
  return DEFAULT_LOCALE;
}

export default getRequestConfig(async () => {
  // The static demo is built once per language (`STATIC_LOCALE`); there is no request to read.
  const locale =
    process.env.STATIC_EXPORT === '1'
      ? isLocale(process.env.STATIC_LOCALE)
        ? process.env.STATIC_LOCALE
        : DEFAULT_LOCALE
      : await detectLocale();
  return {
    locale,
    messages: (await import(`../../messages/${locale}.json`)).default,
  };
});
