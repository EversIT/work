'use client';

import { useEffect, useRef, useState } from 'react';
import { fullName } from '../../lib/format';
import { useOptionalWorkspaceCtx } from '../shell/workspace-context';
import type { Person } from './mention-suggest';

/** The project's people, for the `@` picker of every editor (issues, comments, wiki pages). */
export function usePeople(): () => Person[] {
  // Outside a workspace nobody is offered (the editor still works).
  const ctx = useOptionalWorkspaceCtx();
  // Read when `@` is typed, so the editor (made once) always offers the current members.
  const ref = useRef<Person[]>([]);
  useEffect(() => {
    ref.current = (ctx?.members ?? []).map((m) => ({
      id: m.user_id,
      label: fullName(m),
    }));
  });
  const [get] = useState(() => () => ref.current);
  return get;
}
