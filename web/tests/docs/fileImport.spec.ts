import { expect, test } from '@playwright/test';
import { readImport } from '../../src/docs/importData';

const parse = (name: string, data: BlobPart) => readImport(new File([data], name));

test('텍스트와 마크다운은 UTF-8 서명과 줄 끝만 정규화하고 원문을 유지한다', async () => {
  const text = '  # 한글 🛶\n\n**본문**\t<img src="외부">\n';
  for (const name of ['메모.TXT', '서식.md', '계획.Markdown']) {
    await expect(parse(name, '\uFEFF' + text.replaceAll('\n', '\r\n'))).resolves.toEqual({
      action: 'paste', start: 0, end: 0, text, marks: [],
    });
  }
});

test('CSV와 TSV는 인용 구분자·겹따옴표·공백·빈 셀·마지막 행을 구별한다', async () => {
  for (const [name, d] of [['항목.CSV', ','], ['열.tsv', '\t']]) {
    const input = ['열', '이름', '비고'].join(d) + '\r' +
      ['"가' + d + '나"', '"그는 ""안녕"""', ''].join(d) + '\r\n' +
      ['', '""', ' =1+2 '].join(d) + '\n';
    await expect(parse(name, input)).resolves.toEqual({
      action: 'setTable',
      cells: [['열', '이름', '비고'], ['가' + d + '나', '그는 "안녕"', ''], ['', '', ' =1+2 ']],
    });
  }
  await expect(parse('공란.csv', '빈칸\n\n')).resolves.toEqual({ action: 'setTable', cells: [['빈칸'], ['']] });
});

test('표의 줄바꿈 셀·잘못된 인용·열 개수 불일치는 위치를 밝혀 전체를 거부한다', async () => {
  for (const data of ['"앞\n뒤"', '"끝', '한"글', '"끝"뒤', '"" '])
    await expect(parse('오류.csv', '가,나\n1,' + data)).rejects.toThrow('2행 2열');
  await expect(parse('오류.tsv', '가\t나\n값')).rejects.toThrow('2행이 1열');
});

test('허용 경계는 포함하고 초과한 파일·표·셀은 자르지 않는다', async () => {
  const text = '한'.repeat(21845) + 'a';
  await expect(parse('본문.txt', text)).resolves.toMatchObject({ text });
  await expect(parse('본문.txt', text + 'b')).rejects.toThrow('65,536');
  const cell = '한'.repeat(682) + 'ab';
  await expect(parse('표.csv', cell)).resolves.toMatchObject({ cells: [[cell]] });
  await expect(parse('표.csv', cell + 'c')).rejects.toThrow('2,048');
  const row = ','.repeat(19);
  await expect(parse('표.csv', (row + '\n').repeat(100))).resolves.toHaveProperty('cells.length', 100);
  await expect(parse('표.csv', (row + '\n').repeat(101))).rejects.toThrow('100행');
  await expect(parse('표.csv', row + ',')).rejects.toThrow('20열');
});

test('미지원 형식·잘린 파일·손상 UTF-8·빈 파일과 제어 문자를 거부한다', async () => {
  for (const name of ['계획.md.exe', '문서', '통합.xlsx', '일정.zip', '화면.html'])
    await expect(parse(name, '가')).rejects.toThrow('지원');
  await expect(parse('한글.txt', new Uint8Array([0xed, 0x95]))).rejects.toThrow('UTF-8');
  await expect(parse('이진.txt', '앞\0뒤')).rejects.toThrow('제어 문자');
  await expect(parse('빈.txt', '\uFEFF')).rejects.toThrow('비어');
  const short = new File(['한글'], '원문.txt');
  short.arrayBuffer = async () => new ArrayBuffer(3);
  await expect(readImport(short)).rejects.toThrow('끝까지');
});
