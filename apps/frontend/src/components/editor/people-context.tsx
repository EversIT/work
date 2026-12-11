'use client';

import { createContext, useContext } from 'react';
import type { People } from '../../lib/people';

const PeopleContext = createContext<People>(() => []);

/** Offers these people after `@` in every editor below. */
export const PeopleProvider = PeopleContext.Provider;

export function usePeopleOffered(): People {
  return useContext(PeopleContext);
}
