'use client';

import * as React from 'react';

import type { PlateElementProps } from 'platejs/react';

import { PencilIcon } from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  PlateElement,
  useEditorRef,
  useReadOnly,
  useSelected,
} from 'platejs/react';

import { useMedia } from '@/components/editor/media';

import { cn } from '@/components/editor/plate/lib/utils';
import { FileImage, LegacyMacro, StatusPill } from '@/components/editor/shared';
import { PropertiesReport } from '@/components/wiki/properties-report';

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

/**
 * A page properties report in the text. Until it has a label it asks for one; afterwards it shows
 * the live table, and the label can be changed in place.
 */
export function PropertiesReportElement(props: PlateElementProps) {
  const { element } = props;
  const editor = useEditorRef();
  const readOnly = useReadOnly();
  const t = useTranslations('wiki.report');
  const label = typeof element.label === 'string' ? element.label : '';
  const [draft, setDraft] = React.useState(label);
  const save = () => {
    const next = draft.trim().toLowerCase();
    if (!/^[a-z0-9][a-z0-9_-]{0,49}$/.test(next)) return;
    editor.tf.setNodes({ label: next }, { at: editor.api.findPath(element) });
  };
  return (
    <PlateElement
      {...props}
      className="my-2"
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      {!readOnly && (
        <form
          className="flex items-center gap-2 text-xs text-muted"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <label htmlFor={`report-${element.id ?? 'label'}`}>
            {t('label')}
          </label>
          <input
            id={`report-${element.id ?? 'label'}`}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={save}
            placeholder={t('labelPlaceholder')}
            className="h-7 w-40 rounded border border-separator bg-transparent px-2 text-sm text-foreground"
            data-testid="properties-report-label"
          />
        </form>
      )}
      {label ? (
        <PropertiesReport
          label={label}
          columns={
            Array.isArray(element.columns)
              ? (element.columns as string[])
              : null
          }
        />
      ) : (
        <p className="py-2 text-sm text-muted">{t('needsLabel')}</p>
      )}
      {props.children}
    </PlateElement>
  );
}
