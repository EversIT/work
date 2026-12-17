import { describe, expect, it } from 'vitest';
import { filterToRows, rowsToFilter } from './filter-builder';
import { COMPONENT_FIELD, RELEASE_FIELD } from '../../lib/filter-text';

describe('component and release filters', () => {
  it('are sent as the server fields `component` and `release`', () => {
    const rows = [
      { field: COMPONENT_FIELD, operator: 'in', value: 'c-1' },
      { field: RELEASE_FIELD, operator: 'isNull', value: '' },
    ];
    const f = rowsToFilter(rows, []);
    expect(f).toEqual({
      and: [
        { field: 'component', operator: 'in', value: ['c-1'] },
        { field: 'release', operator: 'isNull' },
      ],
    });
    expect(filterToRows(f)).toEqual([
      { field: COMPONENT_FIELD, operator: 'in', value: 'c-1' },
      { field: RELEASE_FIELD, operator: 'isNull', value: '' },
    ]);
  });
});
