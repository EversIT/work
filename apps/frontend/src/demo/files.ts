import type { AttachmentOut, FileOut } from '../api/generated/model';

/** Uploaded files of the demo, kept in this tab's memory like everything else there. */
const files = new Map<string, { out: FileOut; blob: Blob }>();

export function demoStoreFile(projectId: string, file: File): FileOut {
  const id = crypto.randomUUID();
  const out: FileOut = {
    id,
    name: file.name || 'file',
    content_type: file.type || 'application/octet-stream',
    size: file.size,
    project_id: projectId,
    created_at: new Date().toISOString(),
    url: `/api/v1/files/${id}`,
  };
  files.set(id, { out, blob: file });
  return out;
}

/** The bytes behind `/api/v1/files/{id}`; `null` for a file the demo does not know. */
export function demoFileBlob(url: string): Blob | null {
  const id = /\/files\/([^/?#]+)/.exec(url)?.[1];
  return (id && files.get(id)?.blob) || null;
}

export function demoAttachment(fileId: string): AttachmentOut | null {
  const f = files.get(fileId)?.out;
  if (!f) return null;
  return {
    id: f.id,
    name: f.name,
    content_type: f.content_type,
    size: f.size,
    added_at: new Date().toISOString(),
  };
}
