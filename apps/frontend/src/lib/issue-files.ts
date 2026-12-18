/** A file shown among an issue's attachments. */
export type IssueFile = {
  id: string;
  name: string;
  /** Content type, when known. */
  type?: string;
  /** Shown as a picture (thumbnail and viewer). */
  image: boolean;
  /** A draw.io diagram: transparent, so shown on white. */
  diagram?: boolean;
};

type Stored = { id: string; name: string; content_type?: string };
type Activity = { type: string; content?: unknown; created_at?: string };

const isImage = (type?: string) => !!type && type.startsWith('image/');

const TEXT_TYPES = new Set([
  'application/json',
  'application/xml',
  'application/x-yaml',
  'application/yaml',
  'application/javascript',
  'application/sql',
]);
const TEXT_ENDINGS =
  /\.(txt|log|md|markdown|csv|tsv|json|xml|ya?ml|ini|conf|cfg|toml|env|sql|js|ts|tsx|jsx|py|rs|go|java|sh|ps1|css|html?)$/i;

/** A file whose content can be read as text, and so previewed as such. */
export function isText(f: { name: string; type?: string; image?: boolean }) {
  if (f.image) return false;
  return (
    (!!f.type && (f.type.startsWith('text/') || TEXT_TYPES.has(f.type))) ||
    TEXT_ENDINGS.test(f.name)
  );
}

/** Images in a rich text document (uploaded ones carry a `fileId`). */
export function imagesIn(doc: unknown): IssueFile[] {
  const out: IssueFile[] = [];
  const walk = (n: unknown) => {
    if (Array.isArray(n)) return n.forEach(walk);
    if (!n || typeof n !== 'object') return;
    const node = n as Record<string, unknown>;
    if (node.type === 'img' && typeof node.fileId === 'string')
      out.push({
        id: node.fileId,
        name: typeof node.alt === 'string' && node.alt ? node.alt : 'image',
        image: true,
        ...(node.diagram === true && { diagram: true }),
      });
    walk(node.children);
  };
  walk(doc);
  return out;
}

/** Files shown as cards in a rich text document. */
export function filesIn(doc: unknown): IssueFile[] {
  const out: IssueFile[] = [];
  const walk = (n: unknown) => {
    if (Array.isArray(n)) return n.forEach(walk);
    if (!n || typeof n !== 'object') return;
    const node = n as Record<string, unknown>;
    if (node.type === 'file' && typeof node.fileId === 'string')
      out.push({
        id: node.fileId,
        name: typeof node.name === 'string' && node.name ? node.name : 'file',
        type:
          typeof node.contentType === 'string' ? node.contentType : undefined,
        image: false,
      });
    walk(node.children);
  };
  walk(doc);
  return out;
}

/**
 * Everything an issue carries: images in the description, its own attachments, then the images
 * and files of the comments, oldest first. Each file once.
 */
export function collectFiles(
  own: Stored[],
  description: unknown,
  activities: Activity[],
): IssueFile[] {
  const all: IssueFile[] = [
    ...imagesIn(description),
    ...own.map((f) => ({
      id: f.id,
      name: f.name,
      type: f.content_type,
      image: isImage(f.content_type),
    })),
  ];
  const comments = activities
    .filter((a) => a.type === 'comment')
    .sort((a, b) => (a.created_at ?? '').localeCompare(b.created_at ?? ''));
  for (const a of comments) {
    const c = (a.content ?? {}) as { content?: unknown; files?: unknown };
    all.push(...imagesIn(c.content), ...filesIn(c.content));
    if (Array.isArray(c.files))
      for (const f of c.files as Stored[])
        if (f && typeof f.id === 'string')
          all.push({
            id: f.id,
            name: f.name ?? 'file',
            type: f.content_type,
            image: isImage(f.content_type),
          });
  }
  const seen = new Set<string>();
  return all.filter((f) => !seen.has(f.id) && !!seen.add(f.id));
}
