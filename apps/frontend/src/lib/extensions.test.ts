import { describe, expect, it } from 'vitest';
import {
  isSensitiveScope,
  packageSize,
  pickText,
  scopeKey,
  textBlocks,
} from './extensions';

describe('pickText', () => {
  it('returns a plain string as it is', () => {
    expect(pickText('Hello', 'de')).toBe('Hello');
  });
  it('prefers the reader’s language, then its base language, then English', () => {
    const t = { en: 'Hello', de: 'Hallo', 'pt-BR': 'Olá' };
    expect(pickText(t, 'de')).toBe('Hallo');
    expect(pickText(t, 'de-AT')).toBe('Hallo');
    expect(pickText(t, 'fr')).toBe('Hello');
  });
  it('falls back to any text, and to nothing for what is not text', () => {
    expect(pickText({ fr: 'Salut' }, 'de')).toBe('Salut');
    expect(pickText({ en: 3 }, 'en')).toBe('');
    expect(pickText(null, 'en')).toBe('');
    expect(pickText(undefined, 'en')).toBe('');
  });
});

describe('scopes', () => {
  it('turns a scope into a message key', () => {
    expect(scopeKey('read:issue')).toBe('read_issue');
    expect(scopeKey('network:egress')).toBe('network_egress');
    expect(scopeKey('identity:service')).toBe('identity_service');
    expect(isSensitiveScope('identity:service')).toBe(true);
  });
  it('marks scopes that change things or reach out', () => {
    expect(isSensitiveScope('write:issue')).toBe(true);
    expect(isSensitiveScope('network:egress')).toBe(true);
    expect(isSensitiveScope('network:inbound')).toBe(true);
    expect(isSensitiveScope('read:issue')).toBe(false);
    expect(isSensitiveScope('ui:contribute')).toBe(false);
  });
});

describe('packageSize', () => {
  it('is readable', () => {
    expect(packageSize(900)).toBe('900 B');
    expect(packageSize(1536)).toBe('1.5 KB');
    expect(packageSize(5 * 1024 * 1024)).toBe('5.0 MB');
  });
});

describe('textBlocks', () => {
  it('splits paragraphs and lists, and recognises nothing else', () => {
    expect(textBlocks('One.\n\n- a\n- b\n\nTwo\nlines')).toEqual([
      { kind: 'paragraph', lines: ['One.'] },
      { kind: 'list', lines: ['a', 'b'] },
      { kind: 'paragraph', lines: ['Two', 'lines'] },
    ]);
  });

  it('leaves markup as plain text', () => {
    const [b] = textBlocks(
      '<script>alert(1)</script> **bold** [x](javascript:1)',
    );
    expect(b).toEqual({
      kind: 'paragraph',
      lines: ['<script>alert(1)</script> **bold** [x](javascript:1)'],
    });
  });

  it('keeps a block that only partly looks like a list as a paragraph', () => {
    expect(textBlocks('- a\nb')).toEqual([
      { kind: 'paragraph', lines: ['- a', 'b'] },
    ]);
  });

  it('ignores empty text', () => {
    expect(textBlocks('')).toEqual([]);
    expect(textBlocks('\n\n\n')).toEqual([]);
  });
});
