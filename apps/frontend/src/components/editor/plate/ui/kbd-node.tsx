'use client';

import * as React from 'react';

import type { PlateLeafProps } from 'platejs/react';

import { PlateLeaf } from 'platejs/react';

export function KbdLeaf(props: PlateLeafProps) {
  return (
    <PlateLeaf
      {...props}
      as="kbd"
      className="rounded-lg bg-default px-2 py-0.5 text-sm font-medium text-muted"
    >
      {props.children}
    </PlateLeaf>
  );
}
