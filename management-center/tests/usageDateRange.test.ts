import { describe, expect, test } from 'bun:test';
import { formatSpan, readRange, shortcuts } from '../src/features/usage/dateRange';

const TODAY = '2026-03-02';
const read = (query: string) => readRange(new URLSearchParams(query), TODAY);

describe('usage date range', () => {
  test('presets cover whole days, both ends included', () => {
    expect(read('range=today')).toEqual({ preset: 'today', from: TODAY, to: TODAY });
    expect(read('range=yesterday')).toEqual({
      preset: 'yesterday',
      from: '2026-03-01',
      to: '2026-03-01',
    });
    expect(read('range=7d')).toEqual({ preset: '7d', from: '2026-02-24', to: TODAY });
    expect(read('range=all')).toEqual({ preset: 'all' });
  });

  test('custom dates win over a preset', () => {
    expect(read('range=today&from=2026-01-05&to=2026-01-05')).toEqual({
      preset: 'custom',
      from: '2026-01-05',
      to: '2026-01-05',
    });
  });

  test('links with bad dates or retired presets open the default range', () => {
    for (const query of [
      '',
      'range=30d',
      'from=2026-02-01',
      'from=2026-02-31&to=2026-03-01',
      'from=2026-02-10&to=2026-02-01',
      'from=x&to=y',
    ]) {
      expect(read(query).preset).toBe('7d');
    }
  });

  test('shortcuts handle month and year ends', () => {
    expect(shortcuts('2026-01-15').map(({ from, to }) => [from, to])).toEqual([
      ['2025-12-17', '2026-01-15'],
      ['2026-01-01', '2026-01-15'],
      ['2025-12-01', '2025-12-31'],
    ]);
  });

  test('labels name the year only outside the current one', () => {
    expect(formatSpan('2026-02-10', '2026-02-10', TODAY, 'en')).toBe('Feb 10');
    expect(formatSpan('2026-02-10', '2026-03-01', TODAY, 'en')).not.toContain('2026');
    expect(formatSpan('2025-12-10', '2026-01-02', TODAY, 'en')).toContain('2025');
  });
});
