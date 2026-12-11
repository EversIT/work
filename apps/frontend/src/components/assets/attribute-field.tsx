'use client';

import { Checkbox, Chip, Input, Label, TextField } from '@heroui/react';
import { useQuery } from '@tanstack/react-query';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import type { AttributeOut, QueryUserOut } from '../../api/generated/model';
import { asStrings } from '../../lib/cards';
import { formatDate, toDateTimeInput } from '../../lib/format';
import { routes } from '../../lib/routes';
import { AsyncPicker } from '../ui/async-picker';
import {
  MultiCheck,
  SimpleSelect,
  TextAreaInput,
  TextInput,
} from '../ui/inputs';
import {
  resolveIssues,
  resolveObjects,
  searchIssues,
  searchObjects,
} from './asset-api';

/** The editor for one attribute. `null` clears the value. */
export function AttributeInput({
  attr,
  value,
  onChange,
  projectId,
  users,
}: {
  attr: AttributeOut;
  value: unknown;
  onChange: (v: unknown) => void;
  projectId: string;
  users: QueryUserOut[];
}) {
  const t = useTranslations('assets');
  const label = attr.required ? `${attr.name} *` : attr.name;
  const text = typeof value === 'string' ? value : '';
  const many = (v: string[]) =>
    onChange(v.length === 0 ? null : attr.multiple ? v : v[0]);
  switch (attr.type) {
    case 'textarea':
      return (
        <TextAreaInput
          label={label}
          value={text}
          onChange={(v) => onChange(v || null)}
          maxLength={20000}
        />
      );
    case 'number':
      return (
        <TextField
          type="number"
          value={value === null || value === undefined ? '' : String(value)}
          onChange={(v) => onChange(v === '' ? null : Number(v))}
          fullWidth
        >
          <Label>{label}</Label>
          <Input />
        </TextField>
      );
    case 'boolean':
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
            <Label>{label}</Label>
          </Checkbox.Content>
        </Checkbox>
      );
    case 'date':
      return (
        <TextInput
          label={label}
          type="date"
          value={text.slice(0, 10)}
          onChange={(v) => onChange(v || null)}
        />
      );
    case 'datetime':
      return (
        <TextInput
          label={label}
          type="datetime-local"
          value={toDateTimeInput(value)}
          onChange={(v) => onChange(v ? new Date(v).toISOString() : null)}
        />
      );
    case 'select':
    case 'status': {
      const options = attr.options.map((o) => ({ value: o, label: o }));
      return attr.multiple ? (
        <MultiCheck
          label={label}
          value={asStrings(value)}
          onChange={many}
          options={options}
        />
      ) : (
        <SimpleSelect
          label={label}
          value={asStrings(value)[0] ?? null}
          allowEmpty
          onChange={(v) => onChange(!v || v === '__none' ? null : v)}
          options={options}
          placeholder={t('choose')}
        />
      );
    }
    case 'user': {
      const options = users.map((u) => ({ value: u.id, label: u.name }));
      return attr.multiple ? (
        <MultiCheck
          label={label}
          value={asStrings(value)}
          onChange={many}
          options={options}
        />
      ) : (
        <SimpleSelect
          label={label}
          value={asStrings(value)[0] ?? null}
          allowEmpty
          onChange={(v) => onChange(!v || v === '__none' ? null : v)}
          options={options}
          placeholder={t('choose')}
        />
      );
    }
    case 'reference':
      return (
        <AsyncPicker
          label={label}
          value={asStrings(value)}
          multiple={attr.multiple}
          onChange={many}
          queryKey={`objects:${attr.reference_type_id ?? 'any'}`}
          search={(q) => searchObjects(projectId, q, attr.reference_type_id)}
          resolve={(ids) => resolveObjects(projectId, ids)}
          testId={`attr-${attr.name}`}
        />
      );
    case 'issue':
      return (
        <AsyncPicker
          label={label}
          value={asStrings(value)}
          multiple={attr.multiple}
          onChange={many}
          queryKey={`issues:${projectId}`}
          search={(q) => searchIssues(projectId, q)}
          resolve={resolveIssues}
          testId={`attr-${attr.name}`}
        />
      );
    default:
      return (
        <TextInput
          label={label}
          type={
            attr.type === 'email'
              ? 'email'
              : attr.type === 'url'
                ? 'url'
                : 'text'
          }
          value={text}
          onChange={(v) => onChange(v || null)}
          maxLength={500}
          placeholder={attr.type === 'ipaddress' ? '10.0.0.12' : undefined}
        />
      );
  }
}

/** Objects named by id, as links to their pages. */
function ObjectLinks({ projectId, ids }: { projectId: string; ids: string[] }) {
  const named = useQuery({
    queryKey: ['pick-names', `objects:${projectId}`, [...ids].sort().join(',')],
    queryFn: () => resolveObjects(projectId, ids),
    staleTime: 60_000,
  });
  return (
    <span className="flex flex-wrap gap-1">
      {(named.data ?? []).map((o) => (
        <Link
          key={o.id}
          href={routes.assetObject(o.detail ?? '')}
          className="text-accent hover:underline"
        >
          {o.label}
        </Link>
      ))}
    </span>
  );
}

function IssueLinks({ ids }: { ids: string[] }) {
  const named = useQuery({
    queryKey: ['pick-names', 'issues', [...ids].sort().join(',')],
    queryFn: () => resolveIssues(ids),
    staleTime: 60_000,
  });
  return (
    <span className="flex flex-wrap gap-1">
      {(named.data ?? []).map((i) => (
        <Link
          key={i.id}
          href={routes.browse(i.detail ?? '')}
          className="text-accent hover:underline"
        >
          {i.label}
        </Link>
      ))}
    </span>
  );
}

/** An attribute's value, read-only. Rendered as text (React escapes it). */
export function AttributeValue({
  attr,
  value,
  projectId,
  users,
}: {
  attr: AttributeOut;
  value: unknown;
  projectId: string;
  users: QueryUserOut[];
}) {
  const locale = useLocale();
  if (value === undefined || value === null || value === '')
    return <span className="text-muted">—</span>;
  switch (attr.type) {
    case 'boolean':
      return <span>{value ? '✓' : '—'}</span>;
    case 'date':
      return <span>{formatDate(value, locale)}</span>;
    case 'datetime':
      return <span>{formatDate(value, locale, true)}</span>;
    case 'number':
      return (
        <span>
          {typeof value === 'number'
            ? new Intl.NumberFormat(locale).format(value)
            : String(value)}
        </span>
      );
    case 'select':
    case 'status':
      return (
        <span className="flex flex-wrap gap-1">
          {asStrings(value).map((v) => (
            <Chip key={v} size="sm">
              <Chip.Label>{v}</Chip.Label>
            </Chip>
          ))}
        </span>
      );
    case 'user':
      return (
        <span>
          {asStrings(value)
            .map((id) => users.find((u) => u.id === id)?.name ?? '?')
            .join(', ')}
        </span>
      );
    case 'reference':
      return <ObjectLinks projectId={projectId} ids={asStrings(value)} />;
    case 'issue':
      return <IssueLinks ids={asStrings(value)} />;
    case 'url':
      return typeof value === 'string' && /^https?:\/\//.test(value) ? (
        <a
          href={value}
          target="_blank"
          rel="noopener noreferrer nofollow"
          className="text-accent underline"
        >
          {value}
        </a>
      ) : (
        <span>{String(value)}</span>
      );
    default:
      return <span className="whitespace-pre-wrap">{String(value)}</span>;
  }
}
