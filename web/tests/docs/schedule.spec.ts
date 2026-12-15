import { expect, test } from '@playwright/test';
import { intersect, isoDay, monthWindow, nextMonth, ordinal, readDates, shiftDates, weekday } from '../../src/docs/schedule';

test('달력 일수와 주 경계, 연도 범위를 지키며 윤년과 평년을 구분한다', () => {
  for (const [year, count] of [['1900', 28], ['2000', 29], ['2028', 29], ['2100', 28]]) {
    const month = monthWindow(year + '-02');
    expect(month.days).toHaveLength(count as number);
    expect(weekday(month.weeks[0])).toBe(0);
    expect(isoDay(month.end + 1)).toBe(year + '-03-01');
  }
  expect(isoDay(ordinal('0001-01-01'))).toBe('0001-01-01');
  expect(isoDay(ordinal('9999-12-31') + 1)).toBe('');
  expect(nextMonth('2028-12', 1)).toBe('2029-01');
  expect(nextMonth('2028-01', -1)).toBe('2027-12');
  expect(nextMonth('0001-01', -1)).toBe('');
  expect(nextMonth('9999-12', 1)).toBe('');
  expect(monthWindow('9999-12').days).toHaveLength(31);
});

test('기간은 윤일·연말·미국 일광 절약 시간 경계에서도 시작일과 종료일을 포함해 이동한다', () => {
  const span = readDates('2028-02-28/2028-03-01');
  expect(shiftDates(span, '2028-03-11', true)).toBe('2028-03-11/2028-03-13');
  expect(shiftDates(span, '2028-11-04', true)).toBe('2028-11-04/2028-11-06');
  expect(shiftDates(span, '2028-12-31', true)).toBe('2028-12-31/2029-01-02');
  expect(shiftDates(span, '9999-12-30', true)).toBeUndefined();
  expect(shiftDates(undefined, '2028-02-29', true)).toBe('2028-02-29/2028-02-29');
  expect(shiftDates(undefined, '2028-02-29', false)).toBe('2028-02-29');
  for (const invalid of ['2027-02-29', '2028-03-01/2028-02-28', '0000-01-01', '2028-02-29/', undefined])
    expect(readDates(invalid)).toBeUndefined();
});

test('월간 날짜축 밖의 부분만 잘라내고 월을 가로지르는 기간과 하루 일정을 보존한다', () => {
  const { start, end } = monthWindow('2028-02');
  expect(intersect({ start: start - 1, end: end + 3 }, start, end))
    .toEqual({ from: start, to: end, before: true, after: true });
  expect(intersect({ start: end, end }, start, end)).toEqual({ from: end, to: end, before: false, after: false });
  expect(intersect({ start: end + 1, end: end + 2 }, start, end)).toBeUndefined();
});
