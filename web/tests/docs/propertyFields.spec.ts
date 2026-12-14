import { expect, test } from '@playwright/test';
import type { PropertyKind } from '../../src/docs/commands';
import { fieldError } from '../../src/docs/propertyFields';

const valid = (kind: PropertyKind, value: string) => !fieldError(kind, value, (ko) => ko);

test('날짜와 기간은 실제 달력 날짜와 네 자리 연도, 양 끝 순서를 확인한다', () => {
  for (const day of ['0001-01-01', '2000-02-29', '9999-12-31']) {
    expect(valid('date', day)).toBe(true);
    expect(valid('dateRange', day + '/' + day)).toBe(true);
  }
  for (const day of ['0000-01-01', '1900-02-29', '2028-2-29', '2028-13-01', '2028-04-31', '2028-01-01T00:00Z']) {
    expect(valid('date', day)).toBe(false);
    expect(valid('dateRange', day + '/9999-12-31')).toBe(false);
  }
  for (const range of ['2028-01-01/', '2028-02-01/2028-01-31', '2028-01-01/2028-02-29/']) {
    expect(valid('dateRange', range)).toBe(false);
  }
});

test('URL은 웹 주소만 허용하고 연락처에 잘못된 문자가 있으면 거부한다', () => {
  const email = (local: string) => [local, 'example.invalid'].join('@');
  for (const url of ['https://example.invalid/한글', 'HTTP://[::1]:8080/path']) {
    expect(valid('url', url)).toBe(true);
  }
  for (const url of ['//example.invalid', 'javascript:void(0)', 'data:text/plain,abc', 'https:///example.invalid',
    'https://example.invalid/\t', 'https://example.invalid:99999', 'https://' + email('test')]) {
    expect(valid('url', url)).toBe(false);
  }
  expect(valid('email', email('Name+Event'))).toBe(true);
  for (const part of ['.abc', 'a..b', 'abc.', 'a'.repeat(65), 'a b']) {
    expect(valid('email', email(part))).toBe(false);
  }
  expect(valid('phone', ['+000', '(00)', '0000-0000'].join(' '))).toBe(true);
  for (const phone of ['++000', '000abc', '0(00', '0'.repeat(16), ' 000', '0()00']) {
    expect(valid('phone', phone)).toBe(false);
  }
});

test('위치의 경계 소수와 장소명의 선택적 좌표를 구별한다', () => {
  for (const pair of ['0,0', '-90,180.000', '90,-180', '89.99999999999999999999,0']) {
    expect(valid('location', pair)).toBe(true);
    expect(valid('place', '한글, 이름\n' + pair)).toBe(true);
  }
  for (const pair of ['0', '0,', '0,1,2', '1e2,0', '0,NaN', '90.00000000000000000001,0', '0,-180.00000000000000000001']) {
    expect(valid('location', pair)).toBe(false);
    expect(valid('place', '극장\n' + pair)).toBe(false);
  }
  expect(valid('place', '한글, 이름')).toBe(true);
  for (const name of [' ', '가'.repeat(201), '\n0,0', '극장\n', '극장\n0,0\n0,0'])
    expect(valid('place', name)).toBe(false);
});
