'use client';

import * as React from 'react';

import type { PlateElementProps } from 'platejs/react';

import { PlateElement, useSelected } from 'platejs/react';

import { cn } from '@/components/editor/plate/lib/utils';
import {
  FileImage,
  LegacyMacro,
  StatusPill,
} from '@/components/editor/shared';

/** An uploaded image (`img{fileId}`), loaded through the files API like in the read-only view. */
export function ImageElement(props: PlateElementProps) {
  const { element } = props;
  const selected = useSelected();
  return (
    <PlateElement {...props} className="my-2">
      <div
        contentEditable={false}
        className={cn(
          'rounded-md',
          selected && 'ring-2 ring-pl-ring ring-offset-2'
        )}
      >
        <FileImage
          fileId={element.fileId}
          alt={element.alt}
          width={element.width}
          align={element.align}
        />
      </div>
      {props.children}
    </PlateElement>
  );
}

/** A status lozenge (from Confluence or Jira), kept as it was imported. */
export function StatusElement(props: PlateElementProps) {
  return (
    <PlateElement
      {...props}
      as="span"
      className="inline-block align-baseline"
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      <StatusPill label={props.element.label} color={props.element.color} />
      {props.children}
    </PlateElement>
  );
}

/** Imported content without a counterpart here: shown as a box, kept as stored. */
export function LegacyMacroElement(props: PlateElementProps) {
  return (
    <PlateElement
      {...props}
      className="my-2"
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      <LegacyMacro name={props.element.name} />
      {props.children}
    </PlateElement>
  );
}
