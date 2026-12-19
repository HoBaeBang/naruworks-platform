import { expect, test } from '@playwright/test';
import { planAppend } from '../../src/docs/tableImport';
import { readImport } from '../../src/docs/importData';

const original = [['품명', '번호', '가격'], ['기존', '007', '100']];

test('파일 열을 표 순서로 정렬하고 제목과 기존 행, 한글과 숫자 문자열을 그대로 둔다', async () => {
  const input = await readImport(new File(
    ['\uFEFF가격,번호,품명\r\n"1,200",001," 두부 ""한 모"" "\r\n,1e03,\r\n'],
    '메뉴.csv',
  ));
  if (input.action !== 'setTable') throw new Error('표가 아님');
  const plan = planAppend(original, input.cells, true);
  expect(plan.targets).toEqual([2, 1, 0]);
  expect(plan.append(plan.targets)).toEqual([
    ...original, [' 두부 "한 모" ', '001', '1,200'], ['', '1e03', ''],
  ]);
  expect(original).toEqual([['품명', '번호', '가격'], ['기존', '007', '100']]);
});

test('제목 없는 파일은 첫 행까지 추가하고 사용하지 않은 대상 열은 빈 값으로 둔다', () => {
  const plan = planAppend(original, [['품명', ''], ['=2+2', '  '], ['', '']], false);
  expect(plan.targets).toEqual([-1, -1]);
  expect(plan.append([2, 0])).toEqual([
    ...original, ['', '', '품명'], ['  ', '', '=2+2'], ['', '', ''],
  ]);
});

test('이름을 추측하거나 파일 열을 누락·중복·범위 밖에 연결하지 않는다', () => {
  const plan = planAppend(original, [['품명', ' 번호 '], ['a', 'b']], true);
  expect(plan.targets).toEqual([0, -1]);
  for (const mapping of [[0], [0, -1], [0, 3], [0, 1.5], [0, 1, 2]])
    expect(() => plan.append(mapping)).toThrow('대상 열');
  expect(() => plan.append([1, 1])).toThrow('두 번');
  expect(plan.append([1, 2]).at(-1)).toEqual(['', 'a', 'b']);
});

test('모호한 제목, 제목뿐인 파일과 대상보다 많은 파일 열은 거부한다', () => {
  for (const headers of [['', '나'], ['가', '  '], ['가', ' 가 '], ['가', '가'.normalize('NFD')]]) {
    expect(() => planAppend(original, [headers, ['1', '2']], true)).toThrow('파일의');
    expect(() => planAppend([headers], [['1', '2']], false)).toThrow('기존 표');
  }
  expect(() => planAppend(original, [['품명']], true)).toThrow('추가할 행');
  expect(() => planAppend(original, [['1', '2', '3', '4']], false)).toThrow('열이 더 많');
});

test('기존 제목을 포함한 행 수와 실제 합산 UTF-8 바이트 경계를 지킨다', () => {
  const rows = Array.from({ length: 98 }, () => ['한']);
  expect(planAppend(original, [['품명'], ...rows], true).append([0])).toHaveLength(100);
  expect(() => planAppend(original, [...rows, ['끝']], false)).toThrow('100행');
  const full = [['a'], ...Array.from({ length: 31 }, () => ['가'.repeat(682) + '12'])];
  const exact = [['a'], ['나'.repeat(682) + '1']];
  expect(planAppend(full, exact, true).append([0])).toHaveLength(33);
  expect(() => planAppend(full, exact, false)).toThrow('65,536');
});
