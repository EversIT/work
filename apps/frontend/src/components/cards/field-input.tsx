'use client';

import { isEmptyDoc } from '../../lib/rich';
import { RichEditor } from '../rich/lazy';
import { usePeople } from '../rich/use-people';
import { Checkbox, Input, Label, TextField } from '@heroui/react';
import { useTranslations } from 'next-intl';
import type { FieldOut } from '../../api/generated/model';
import { asStrings } from '../../lib/cards';
import { fullName, toDateInput, toDateTimeInput } from '../../lib/format';
import { UserAvatar } from '../shell/user-avatar';
import { InlinePicker } from '../ui/inline-picker';
import { AsyncPicker } from '../ui/async-picker';
import {
  resolveObjects,
  searchObjects,
  useAssetProject,
} from '../assets/asset-api';
import {
  MultiCheck,
  SimpleSelect,
  TextAreaInput,
  TextInput,
} from '../ui/inputs';

type Member = { user_id: string; first_name: string; last_name: string };

export function itemsOf(field: FieldOut): string[] {
  const items = field.items as unknown;
  return Array.isArray(items)
    ? items.map((i) => String((i as { item: unknown }).item))
    : [];
}

/**
 * Editor for one field, driven by the field definition. `onChange` receives the value in the shape
 * the API expects (string, number, boolean, or list of strings); `null` clears the field.
 */
export function FieldInput({
  field,
  value,
  onChange,
  members,
  label,
  hideLabel,
  inline,
}: {
  field: FieldOut;
  value: unknown;
  onChange: (v: unknown) => void;
  members: Member[];
  /** In the details column: values as text that turns into a search field (Jira's style). */
  inline?: boolean;
  label?: string;
  /** Label only for screen readers (the caller draws its own, e.g. in a table-like row). */
  hideLabel?: boolean;
}) {
  const t = useTranslations('cards');
  const people = usePeople();
  const name = label ?? field.name;
  switch (field.type) {
    case 'text':
    case 'email':
    case 'url':
      return (
        <TextInput
          hideLabel={hideLabel}
          label={name}
          type={
            field.type === 'email'
              ? 'email'
              : field.type === 'url'
                ? 'url'
                : 'text'
          }
          value={typeof value === 'string' ? value : ''}
          onChange={(v) => onChange(v === '' ? null : v)}
          maxLength={field.type === 'text' ? 500 : 2000}
        />
      );
    case 'rich':
      return (
        <div className="flex flex-col gap-1">
          <span className="text-sm font-medium">{name}</span>
          <RichEditor
            label={name}
            value={value}
            testId={`rich-${field.slug}`}
            people={people}
            onChange={(doc) => onChange(isEmptyDoc(doc) ? null : doc)}
          />
        </div>
      );
    case 'text_area':
      return (
        <TextAreaInput
          hideLabel={hideLabel}
          label={name}
          value={typeof value === 'string' ? value : ''}
          onChange={(v) => onChange(v === '' ? null : v)}
          maxLength={20000}
        />
      );
    case 'number':
    case 'percentage':
    case 'currency':
      return (
        <TextField
          type="number"
          value={value === null || value === undefined ? '' : String(value)}
          onChange={(v) => onChange(v === '' ? null : Number(v))}
          fullWidth
        >
          <Label className={hideLabel ? 'sr-only' : undefined}>{name}</Label>
          <Input />
        </TextField>
      );
    case 'checkbox':
      return (
        <Checkbox
          className="flex flex-row items-center gap-2"
          isSelected={value === true}
          onChange={(v) => onChange(v)}
        >
          <Checkbox.Control>
            <Checkbox.Indicator />
          </Checkbox.Control>
          <Checkbox.Content>
            <Label>{name}</Label>
          </Checkbox.Content>
        </Checkbox>
      );
    case 'date':
      return (
        <TextInput
          hideLabel={hideLabel}
          label={name}
          type="date"
          value={toDateInput(value)}
          onChange={(v) => onChange(v === '' ? null : v)}
        />
      );
    case 'date_time':
      return (
        <TextInput
          hideLabel={hideLabel}
          label={name}
          type="datetime-local"
          value={toDateTimeInput(value)}
          onChange={(v) =>
            onChange(v === '' ? null : new Date(v).toISOString())
          }
        />
      );
    case 'dropdown':
    case 'label': {
      const options = itemsOf(field).map((i) => ({ value: i, label: i }));
      if (inline)
        return (
          <InlinePicker
            label={name}
            value={asStrings(value)}
            multiple={field.multiple || field.type === 'label'}
            options={options}
            onChange={(v) =>
              onChange(
                v.length === 0
                  ? null
                  : field.multiple || field.type === 'label'
                    ? v
                    : v[0],
              )
            }
          />
        );
      return field.multiple ? (
        <MultiCheck
          hideLabel={hideLabel}
          label={name}
          value={asStrings(value)}
          onChange={(v) => onChange(v.length ? v : null)}
          options={options}
        />
      ) : (
        <SimpleSelect
          hideLabel={hideLabel}
          label={name}
          value={asStrings(value)[0] ?? null}
          allowEmpty
          onChange={(v) => onChange(v === null || v === '__none' ? null : v)}
          options={options}
          placeholder={t('select')}
        />
      );
    }
    case 'user': {
      const options = members.map((m) => ({
        value: m.user_id,
        label: fullName(m),
        lead: <UserAvatar user={m} size="sm" />,
      }));
      if (inline)
        return (
          <InlinePicker
            label={name}
            value={asStrings(value)}
            multiple={field.multiple}
            options={options}
            empty={field.is_assignee ? t('unassigned') : undefined}
            onChange={(v) =>
              onChange(v.length === 0 ? null : field.multiple ? v : v[0])
            }
          />
        );
      return field.multiple ? (
        <MultiCheck
          hideLabel={hideLabel}
          label={name}
          value={asStrings(value)}
          onChange={(v) => onChange(v.length ? v : null)}
          options={options}
        />
      ) : (
        <SimpleSelect
          hideLabel={hideLabel}
          label={name}
          value={asStrings(value)[0] ?? null}
          allowEmpty
          onChange={(v) => onChange(v === null || v === '__none' ? null : v)}
          options={options}
          placeholder={t('select')}
        />
      );
    }
    case 'asset':
      return (
        <AssetFieldInput
          field={field}
          value={value}
          onChange={onChange}
          label={name}
          hideLabel={hideLabel}
        />
      );
    default:
      return null; // stage / card references are managed elsewhere
  }
}

/** Objects of the field's type (or a type below it), searched by name. */
function AssetFieldInput({
  field,
  value,
  onChange,
  label,
  hideLabel,
}: {
  field: FieldOut;
  value: unknown;
  onChange: (v: unknown) => void;
  label: string;
  hideLabel?: boolean;
}) {
  const projectId = useAssetProject();
  if (!projectId) return null;
  return (
    <AsyncPicker
      label={label}
      hideLabel={hideLabel}
      value={asStrings(value)}
      multiple={field.multiple}
      onChange={(v) =>
        onChange(v.length === 0 ? null : field.multiple ? v : v[0])
      }
      queryKey={`objects:${field.data_asset_type_id ?? 'any'}`}
      search={(q) => searchObjects(projectId, q, field.data_asset_type_id)}
      resolve={(ids) => resolveObjects(projectId, ids)}
      testId={`asset-${field.slug}`}
    />
  );
}
