'use client';

import * as React from 'react';

import type { TComboboxInputElement, TMentionElement } from 'platejs';
import type { PlateElementProps } from 'platejs/react';

import { IS_APPLE, KEYS } from 'platejs';
import {
  PlateElement,
  useFocused,
  useReadOnly,
  useSelected,
} from 'platejs/react';
import { useTranslations } from 'next-intl';

import { cn } from '@/components/editor/plate/lib/utils';
import { useMounted } from '@/components/editor/plate/hooks/use-mounted';
import { usePeopleOffered } from '@/components/editor/people-context';
import { initials, matchPeople } from '@/lib/people';

import {
  InlineCombobox,
  InlineComboboxContent,
  InlineComboboxEmpty,
  InlineComboboxGroup,
  InlineComboboxGroupLabel,
  InlineComboboxInput,
  InlineComboboxItem,
} from './inline-combobox';

/** Somebody tagged with `@`: a pill with the name as it was when they were tagged. */
export function MentionElement(
  props: PlateElementProps<TMentionElement> & {
    prefix?: string;
  },
) {
  const { element } = props;
  const selected = useSelected();
  const focused = useFocused();
  const mounted = useMounted();
  const readOnly = useReadOnly();

  return (
    <PlateElement
      {...props}
      className={cn(
        'rich-mention inline-block align-baseline',
        !readOnly && 'cursor-pointer',
        selected && focused && 'ring-2 ring-pl-ring',
        element.children[0][KEYS.bold] === true && 'font-bold',
        element.children[0][KEYS.italic] === true && 'italic',
        element.children[0][KEYS.underline] === true && 'underline',
      )}
      attributes={{
        ...props.attributes,
        contentEditable: false,
        'data-slate-value': element.value,
        'data-mention': String(element.userId ?? ''),
        draggable: true,
      }}
    >
      {mounted && IS_APPLE ? (
        // Mac OS IME https://github.com/ianstormtaylor/slate/issues/3490
        <>
          {props.children}
          {props.prefix ?? '@'}
          {element.value}
        </>
      ) : (
        // Others like Android https://github.com/ianstormtaylor/slate/pull/5360
        <>
          {props.prefix ?? '@'}
          {element.value}
          {props.children}
        </>
      )}
    </PlateElement>
  );
}

/** A steady colour per person, so the same face shows up in the same colour every time. */
function avatarColor(id: string) {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) % 360;
  return `oklch(0.58 0.13 ${h})`;
}

/** What is typed after `@`: offers the project's people; choosing one inserts the mention. */
export function MentionInputElement(
  props: PlateElementProps<TComboboxInputElement>,
) {
  const { editor, element } = props;
  const t = useTranslations('editor');
  const people = usePeopleOffered();
  const [search, setSearch] = React.useState('');
  const matches = matchPeople(people(), search);

  return (
    <PlateElement {...props} as="span">
      <InlineCombobox
        value={search}
        element={element}
        setValue={setSearch}
        showTrigger={false}
        trigger="@"
        filter={false}
      >
        <span className="inline-block rounded-full bg-accent-soft px-2 py-px align-baseline text-accent-soft-foreground">
          @<InlineComboboxInput />
        </span>

        <InlineComboboxContent
          className="my-1.5 w-[280px]"
          data-testid="mention-list"
        >
          <InlineComboboxEmpty>{t('noPeople')}</InlineComboboxEmpty>

          <InlineComboboxGroup>
            <InlineComboboxGroupLabel>{t('people')}</InlineComboboxGroupLabel>
            {matches.map((person) => (
              <InlineComboboxItem
                key={person.id}
                value={person.id}
                data-testid="mention-option"
                onClick={() => {
                  editor.tf.insertNodes({
                    type: KEYS.mention,
                    userId: person.id,
                    value: person.label.slice(0, 200),
                    children: [{ text: '' }],
                  });
                  editor.tf.move({ unit: 'offset' });
                  editor.tf.insertText(' ');
                }}
              >
                {/* The initials are drawn by CSS, so the option's text is only the name. */}
                <span
                  aria-hidden
                  data-initials={initials(person.label)}
                  style={{ backgroundColor: avatarColor(person.id) }}
                  className="flex size-7 shrink-0 items-center justify-center rounded-full font-semibold text-[11px] text-white before:content-[attr(data-initials)]"
                />
                <span className="ed-item-title">{person.label}</span>
              </InlineComboboxItem>
            ))}
          </InlineComboboxGroup>
        </InlineComboboxContent>
      </InlineCombobox>

      {props.children}
    </PlateElement>
  );
}
