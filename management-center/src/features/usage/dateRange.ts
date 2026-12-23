/** Days in usage reports are UTC dates, written YYYY-MM-DD. */
export const utcDay = (date: string) => new Date(`${date}T00:00:00Z`);
export const todayUtc = () => new Date().toISOString().slice(0, 10);

export const PRESETS = ['today', 'yesterday', '7d', 'all'] as const;
export type Preset = (typeof PRESETS)[number];
export const DEFAULT_PRESET: Preset = '7d';

/** Both ends are included. A missing end is open. */
export interface DateSpan {
  from?: string;
  to?: string;
}

export interface UsageRange extends DateSpan {
  preset: Preset | 'custom';
}

export const isPreset = (value: string | null): value is Preset =>
  PRESETS.some((preset) => preset === value);

export function addDays(date: string, days: number): string {
  const day = utcDay(date);
  day.setUTCDate(day.getUTCDate() + days);
  return day.toISOString().slice(0, 10);
}

/** Rejects malformed dates and ones that roll over, such as 2026-02-31. */
function isDate(value: string | null): value is string {
  if (!value || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const day = utcDay(value);
  return !Number.isNaN(day.getTime()) && day.toISOString().startsWith(value);
}

function presetSpan(preset: Preset, today: string): DateSpan {
  if (preset === 'all') return {};
  if (preset === 'yesterday') {
    const yesterday = addDays(today, -1);
    return { from: yesterday, to: yesterday };
  }
  return { from: preset === '7d' ? addDays(today, -6) : today, to: today };
}

/** The range in the page URL: `from` and `to` for custom dates, otherwise a `range` preset. */
export function readRange(params: URLSearchParams, today: string): UsageRange {
  const from = params.get('from');
  const to = params.get('to');
  if (isDate(from) && isDate(to) && from <= to) return { preset: 'custom', from, to };
  const value = params.get('range');
  const preset = isPreset(value) ? value : DEFAULT_PRESET;
  return { preset, ...presetSpan(preset, today) };
}

/** One-tap spans offered above the calendar. */
export function shortcuts(today: string): { label: string; from: string; to: string }[] {
  const monthStart = `${today.slice(0, 7)}-01`;
  const lastMonthEnd = addDays(monthStart, -1);
  return [
    { label: 'Last 30 days', from: addDays(today, -29), to: today },
    { label: 'This month', from: monthStart, to: today },
    { label: 'Last month', from: `${lastMonthEnd.slice(0, 7)}-01`, to: lastMonthEnd },
  ];
}

/** "Dec 10 – 17", with the year only when a date falls outside the current one. */
export function formatSpan(from: string, to: string, today: string, language: string): string {
  const year = today.slice(0, 4);
  const format = new Intl.DateTimeFormat(language, {
    month: 'short',
    day: 'numeric',
    year: from.startsWith(year) && to.startsWith(year) ? undefined : 'numeric',
    timeZone: 'UTC',
  });
  return format.formatRange(utcDay(from), utcDay(to));
}
