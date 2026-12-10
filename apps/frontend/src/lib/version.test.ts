import { beforeEach, describe, expect, it } from 'vitest';
import {
  dismissUpdate,
  frontendVersion,
  isDevBuild,
  updateDismissed,
  versionsDiffer,
} from './version';

describe('versions', () => {
  beforeEach(() => localStorage.clear());

  it('reads the version the image was built with', () => {
    expect(frontendVersion('0.2.0')).toBe('0.2.0');
    expect(frontendVersion(' v1.0.0 ')).toBe('1.0.0');
    expect(frontendVersion('dev-1a2b3c4')).toBe('dev-1a2b3c4');
    expect(frontendVersion(undefined)).toBe('dev');
    expect(frontendVersion('')).toBe('dev');
    expect(frontendVersion('<script>')).toBe('dev');
  });

  it('warns about mixed releases, never about development builds', () => {
    expect(versionsDiffer('0.2.0', '0.1.0')).toBe(true);
    expect(versionsDiffer('0.2.0', '0.2.0')).toBe(false);
    expect(versionsDiffer('dev', '0.2.0')).toBe(false);
    expect(versionsDiffer('0.2.0', 'dev-1a2b3c4')).toBe(false);
    expect(isDevBuild('dev-abc')).toBe(true);
    expect(isDevBuild('1.0.0')).toBe(false);
  });

  it('remembers a closed update notice for that version only', () => {
    expect(updateDismissed('0.2.0')).toBe(false);
    dismissUpdate('0.2.0');
    expect(updateDismissed('0.2.0')).toBe(true);
    expect(updateDismissed('0.3.0')).toBe(false);
  });
});
