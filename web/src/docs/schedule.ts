import { calendarDate } from './propertyFields';

const DAY = 86_400_000;
// 날짜 셀은 시각이 없는 그레고리력 날짜다. UTC 자정의 일련번호로 계산하면
// 기기 시차나 일광 절약 시간 변경이 시작일과 기간에 영향을 주지 않는다.
export const ordinal = (date: string) => Date.parse(date + 'T00:00:00Z') / DAY;
const min = ordinal('0001-01-01');
const max = ordinal('9999-12-31');
export const isoDay = (day: number) => day >= min && day <= max
  ? new Date(day * DAY).toISOString().slice(0, 10) : '';
export const weekday = (day: number) => ((day + 4) % 7 + 7) % 7;
export type Span = { start: number; end: number };

export function readDates(value: unknown): Span | undefined {
  if (typeof value !== 'string') return;
  const [start, end = start, extra] = value.split('/');
  if (extra !== undefined || !calendarDate(start) || !calendarDate(end) || end < start) return;
  return { start: ordinal(start), end: ordinal(end) };
}

export function shiftDates(span: Span | undefined, date: string, range: boolean) {
  if (!calendarDate(date)) return;
  if (!range) return date;
  const end = isoDay(ordinal(date) + (span ? span.end - span.start : 0));
  return end ? date + '/' + end : undefined;
}

export function nextMonth(month: string, delta: number) {
  const [year, m] = month.split('-').map(Number);
  const index = (year - 1) * 12 + m - 1 + delta;
  if (index < 0 || index >= 9999 * 12) return '';
  return String(1 + Math.floor(index / 12)).padStart(4, '0') + '-' + String(index % 12 + 1).padStart(2, '0');
}

export function monthWindow(month: string) {
  const start = ordinal(month + '-01');
  const next = nextMonth(month, 1);
  const end = next ? ordinal(next + '-01') - 1 : max;
  const first = start - weekday(start);
  return {
    start, end,
    days: Array.from({ length: end - start + 1 }, (_, i) => start + i),
    weeks: Array.from({ length: Math.ceil((end - first + 1) / 7) }, (_, i) => first + 7 * i),
  };
}

export function intersect(span: Span, start: number, end: number) {
  const a = Math.max(span.start, start), b = Math.min(span.end, end);
  if (a > b) return;
  return { from: a, to: b, before: span.start < a, after: span.end > b };
}
