import type { AttachmentOut, FileOut } from '../api/generated/model';
import { demoLibraryBlob, demoLogoBlob } from './logos';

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

// A one-page PDF, so the demo has a file that is not a picture to show and open.
const PDF =
  '%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F1 4 0 R>>>>/Contents 5 0 R>>endobj\n4 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\n5 0 obj<</Length 68>>stream\nBT /F1 24 Tf 72 760 Td (Release checklist - demo document) Tj ET\nendstream endobj\ntrailer<</Root 1 0 R>>\n%%EOF';

/** A file that is there from the start, under a fixed id. */
export function seedDemoFile(id: string, name: string): FileOut {
  const blob = new Blob([PDF], { type: 'application/pdf' });
  const out: FileOut = {
    id,
    name,
    content_type: blob.type,
    size: blob.size,
    project_id: '',
    created_at: new Date().toISOString(),
    url: `/api/v1/files/${id}`,
  };
  files.set(id, { out, blob });
  return out;
}

/** The bytes behind `/api/v1/files/{id}`; `null` for a file the demo does not know. */
export function demoFileBlob(url: string): Blob | null {
  if (url.includes('/logos/')) return demoLogoBlob(url);
  if (url.includes('/shape-libraries/')) return demoLibraryBlob(url);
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
