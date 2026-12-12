/**
 * Reads CSV as spreadsheets write it: commas or semicolons (Excel in German), quoted fields with
 * line breaks and doubled quotes inside. Returns the rows; the first is usually the header.
 */
export function parseCsv(text: string): string[][] {
  const src = text.replace(/^﻿/, '');
  const firstLine = src.split(/\r?\n/, 1)[0] ?? '';
  const sep =
    (firstLine.match(/;/g)?.length ?? 0) > (firstLine.match(/,/g)?.length ?? 0)
      ? ';'
      : firstLine.includes('\t') && !firstLine.includes(',')
        ? '\t'
        : ',';
  const rows: string[][] = [];
  let row: string[] = [];
  let field = '';
  let quoted = false;
  for (let i = 0; i < src.length; i++) {
    const ch = src[i];
    if (quoted) {
      if (ch === '"') {
        if (src[i + 1] === '"') {
          field += '"';
          i++;
        } else quoted = false;
      } else field += ch;
    } else if (ch === '"' && field === '') quoted = true;
    else if (ch === sep) {
      row.push(field);
      field = '';
    } else if (ch === '\n' || ch === '\r') {
      if (ch === '\r' && src[i + 1] === '\n') i++;
      row.push(field);
      field = '';
      if (row.some((f) => f !== '')) rows.push(row);
      row = [];
    } else field += ch;
  }
  row.push(field);
  if (row.some((f) => f !== '')) rows.push(row);
  return rows;
}

/** Rows as records by header; repeated headers (Jira's "Labels", "Comment") collect all values. */
export function records(rows: string[][]): {
  headers: string[];
  get: (row: string[], header: string) => string;
  all: (row: string[], header: string) => string[];
  rows: string[][];
} {
  const headers = (rows[0] ?? []).map((h) => h.trim());
  const idx = (h: string) =>
    headers.flatMap((x, i) => (x.toLowerCase() === h.toLowerCase() ? [i] : []));
  return {
    headers,
    rows: rows.slice(1),
    get: (row, h) => (row[idx(h)[0] ?? -1] ?? '').trim(),
    all: (row, h) =>
      idx(h)
        .map((i) => (row[i] ?? '').trim())
        .filter(Boolean),
  };
}
