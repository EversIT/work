export type FileKind = 'image' | 'document' | 'other';

/** What a file is for the filter chips: pictures, documents (text, PDF, office), anything else. */
export function fileKind(contentType: string): FileKind {
  if (contentType.startsWith('image/')) return 'image';
  if (
    contentType.startsWith('text/') ||
    contentType === 'application/pdf' ||
    contentType === 'application/json' ||
    contentType.includes('officedocument') ||
    contentType.includes('msword') ||
    contentType.includes('opendocument')
  )
    return 'document';
  return 'other';
}

/** `1.5 MB`, with 1000 as the step like the file dialogs of most systems. */
export function formatSize(bytes: number, locale = 'en'): string {
  if (bytes < 1000) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB'];
  let v = bytes / 1000;
  let i = 0;
  while (v >= 1000 && i < units.length - 1) {
    v /= 1000;
    i++;
  }
  return `${v.toLocaleString(locale, { maximumFractionDigits: v < 10 ? 1 : 0 })} ${units[i]}`;
}

type Row = {
  name: string;
  content_type: string;
  key: string;
  title: string;
};

/** The files of a kind (or all) whose name, issue key or issue title contains the text. */
export function filterFiles<T extends Row>(
  files: T[],
  kind: FileKind | 'all',
  text: string,
): T[] {
  const q = text.trim().toLowerCase();
  return files.filter(
    (f) =>
      (kind === 'all' || fileKind(f.content_type) === kind) &&
      (!q ||
        f.name.toLowerCase().includes(q) ||
        f.key.toLowerCase().includes(q) ||
        f.title.toLowerCase().includes(q)),
  );
}
