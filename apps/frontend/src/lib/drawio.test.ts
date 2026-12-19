import { describe, expect, it } from 'vitest';
import { DEFAULT_DRAWIO_URL, DRAWIO_LIBRARIES, parseDrawioUrl } from './drawio';
import { buildCsp } from './csp';

describe('draw.io libraries', () => {
  it('puts the AWS icons in the sidebar from the start', () => {
    expect(DRAWIO_LIBRARIES).toContain('aws4');
    expect(DRAWIO_LIBRARIES).toContain('aws3d');
  });
});

describe('draw.io address', () => {
  it('defaults to the public embed and can be turned off', () => {
    expect(parseDrawioUrl(undefined)).toBe(DEFAULT_DRAWIO_URL);
    expect(parseDrawioUrl('')).toBe(DEFAULT_DRAWIO_URL);
    expect(parseDrawioUrl('off')).toBeNull();
  });
  it('takes https, or http on this machine, and drops the query', () => {
    expect(parseDrawioUrl('https://draw.example.test/app/?x=1#y')).toBe(
      'https://draw.example.test/app/',
    );
    expect(parseDrawioUrl('http://localhost:8080/')).toBe(
      'http://localhost:8080/',
    );
    expect(parseDrawioUrl('http://draw.example.test/')).toBeNull();
    expect(parseDrawioUrl('javascript:alert(1)')).toBeNull();
  });
  it('lets the page frame that origin only', () => {
    expect(buildCsp('n', false, 'https://embed.diagrams.net')).toContain(
      "frame-src 'self' https://embed.diagrams.net",
    );
    expect(buildCsp('n', false, null)).toContain("frame-src 'self'");
    expect(buildCsp('n', false, null)).not.toContain('diagrams');
  });
});
