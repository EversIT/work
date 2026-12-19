'use client';

import { useListShapeLibraries } from '../api/generated/diagrams/diagrams';
import { body } from './api';

/** The shape libraries an admin added for the diagram editor. */
export function useShapeLibraries() {
  const q = useListShapeLibraries({ query: { staleTime: 30_000 } });
  return { libraries: body(q.data) ?? [], ready: !q.isPending };
}

/** Where the editor asks for the content of a library; the page answers with its own token. */
export const libraryContentUrl = (id: string, version: number) =>
  `/api/v1/shape-libraries/${id}/content?v=${version}`;

/** The `clibs` value of the editor's address for these libraries (`R` = content from the page). */
export function libraryParam(
  libs: { id: string; name: string; version: number }[],
): string {
  return libs
    .map(
      (l) =>
        'R' +
        encodeURIComponent(
          JSON.stringify([l.id, l.name, libraryContentUrl(l.id, l.version)]),
        ),
    )
    .join(';');
}
