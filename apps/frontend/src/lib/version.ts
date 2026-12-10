// The version of this frontend, and the rules for showing an update. Pure, so it can be tested.

/** As the server sees `WORK_VERSION` (`0.2.0`, `v0.2.0`, `dev-1a2b3c4`); anything odd is `dev`. */
export function frontendVersion(raw: string | undefined): string {
  const v = (raw ?? '').trim().replace(/^v/, '');
  return /^[0-9A-Za-z][0-9A-Za-z.+-]{0,63}$/.test(v) ? v : 'dev';
}

/** Builds that are not releases (`dev`, `dev-1a2b3c4`). */
export function isDevBuild(version: string): boolean {
  return version === 'dev' || version.startsWith('dev-');
}

/** Frontend and backend come from different releases (a half-done upgrade). */
export function versionsDiffer(frontend: string, backend: string): boolean {
  if (isDevBuild(frontend) || isDevBuild(backend)) return false;
  return frontend !== backend;
}

const DISMISSED = 'work.updateDismissed';

/** The update banner stays away for the version it was closed for, and returns for the next. */
export function updateDismissed(latest: string): boolean {
  try {
    return localStorage.getItem(DISMISSED) === latest;
  } catch {
    return false;
  }
}

export function dismissUpdate(latest: string) {
  try {
    localStorage.setItem(DISMISSED, latest);
  } catch {
    // storage may be unavailable; the banner then shows again next time
  }
}
