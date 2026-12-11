'use client';

import * as React from 'react';

import type { PlateElementProps } from 'platejs/react';

import { PencilIcon } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { PlateElement, useReadOnly, useSelected } from 'platejs/react';

import { useMedia } from '@/components/editor/media';

import { cn } from '@/components/editor/plate/lib/utils';
import { FileImage, LegacyMacro, StatusPill } from '@/components/editor/shared';

/** An uploaded image (`img{fileId}`), loaded through the files API like in the read-only view. */
export function ImageElement(props: PlateElementProps) {
  const { element } = props;
  const selected = useSelected();
  const readOnly = useReadOnly();
  const media = useMedia();
  const t = useTranslations('editor');
  // A draw.io diagram opens again in draw.io: double click, or the button on it.
  const editable =
    element.diagram === true &&
    media.diagrams &&
    !readOnly &&
    typeof element.fileId === 'string';
  const edit = () =>
    media.openDiagram({
      id: element.id as string | undefined,
      fileId: element.fileId as string,
    });
  return (
    <PlateElement {...props} className="my-2">
      <div
        contentEditable={false}
        className={cn(
          'group/img relative rounded-md',
          selected && 'ring-2 ring-pl-ring ring-offset-2',
          editable && 'cursor-pointer',
        )}
        onDoubleClick={editable ? edit : undefined}
        data-testid={element.diagram ? 'rich-diagram-block' : undefined}
      >
        {editable && (
          <button
            type="button"
            onClick={edit}
            className="absolute top-2 right-2 z-10 flex items-center gap-1.5 rounded-lg border border-border bg-surface/95 px-2.5 py-1 text-xs font-medium opacity-0 shadow-sm transition group-hover/img:opacity-100 focus-visible:opacity-100"
            data-testid="rich-diagram-edit"
          >
            <PencilIcon className="size-3.5" />
            {t('editDiagram')}
          </button>
        )}
        <FileImage
          fileId={element.fileId}
          alt={element.alt}
          width={element.width}
          align={element.align}
          diagram={element.diagram === true}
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
