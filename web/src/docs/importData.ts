import type { Paste } from './paste';

export type FileOperation = Paste | { action: 'setTable'; cells: string[][] };
export const fileTypes = '.txt,.md,.markdown,.csv,.tsv';
const maxSize = 65536;

export class ImportError extends Error {
  constructor(ko: string, readonly en: string) {
    super(ko);
  }
}

// 일반 표는 한 줄 셀만 허용한다. 닫는 따옴표 뒤의 문자나 잘못된 행을 버리지 않는다.
function parseRows(text: string, delimiter: string) {
  const rows: string[][] = [];
  const encoder = new TextEncoder();
  for (const [r, line] of text.replace(/\n$/, '').split('\n').entries()) {
    if (r === 100) throw new ImportError('제목을 포함해 100행까지 가져올 수 있습니다.', 'Use up to 100 rows including the header.');
    const row: string[] = [];
    let pos = 0;
    while (pos <= line.length) {
      if (row.length === 20) throw new ImportError(`${r + 1}행이 20열을 넘습니다.`, `Row ${r + 1} exceeds 20 columns.`);
      const location = `${r + 1}행 ${row.length + 1}열`;
      const cell = `Row ${r + 1}, column ${row.length + 1}`;
      let value = '';
      if (line[pos] === '"') {
        pos++;
        while (true) {
          const end = line.indexOf('"', pos);
          if (end === -1) throw new ImportError(
            `${location}의 따옴표가 닫히지 않았거나 셀 안에 줄바꿈이 있습니다. 일반 표는 한 줄 셀만 지원합니다.`,
            `${cell} has an unclosed quote or a line break. Simple tables only support single-line cells.`,
          );
          value += line.slice(pos, end);
          pos = end + 1;
          if (line[pos] !== '"') break;
          value += '"';
          pos++;
        }
      } else {
        const start = pos;
        while (pos < line.length && line[pos] !== delimiter && line[pos] !== '"') pos++;
        value = line.slice(start, pos);
      }
      if (pos < line.length && line[pos] !== delimiter)
        throw new ImportError(`${location}의 따옴표 위치를 확인해 주세요.`, `Check the quotes in ${cell}.`);
      if (encoder.encode(value).length > 2048)
        throw new ImportError(`${location}이 2,048바이트를 넘습니다.`, `${cell} exceeds 2,048 bytes.`);
      row.push(value);
      pos++;
    }
    if (r && row.length !== rows[0].length)
      throw new ImportError(
        `${r + 1}행이 ${row.length}열입니다. 첫 행과 같은 ${rows[0].length}열로 맞춰 주세요.`,
        `Row ${r + 1} has ${row.length} columns. Match the first row (${rows[0].length}).`,
      );
    rows.push(row);
  }
  return rows;
}

export async function readImport(file: File): Promise<FileOperation> {
  const extension = file.name.slice(file.name.lastIndexOf('.')).toLowerCase();
  if (!fileTypes.split(',').includes(extension))
    throw new ImportError('TXT, Markdown, CSV, TSV 파일만 지원합니다.', 'Choose a TXT, Markdown, CSV or TSV file.');
  if (file.size > maxSize)
    throw new ImportError('파일 크기가 65,536바이트를 넘습니다.', 'The file exceeds 65,536 bytes.');
  const bytes = await file.arrayBuffer();
  if (bytes.byteLength !== file.size)
    throw new ImportError('파일을 끝까지 읽지 못했습니다.', 'The file could not be read in full.');
  let text: string;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(bytes).replace(/\r\n?/g, '\n');
  } catch {
    throw new ImportError('UTF-8로 저장한 파일을 선택해 주세요.', 'Choose a file saved as UTF-8.');
  }
  if (!text) throw new ImportError('파일이 비어 있습니다.', 'The file is empty.');
  // eslint-disable-next-line no-control-regex -- 탭과 줄바꿈 이외의 제어 문자를 포함하는 이진 파일을 거부한다.
  if (/[\x00-\x08\x0b-\x1f\x7f-\x9f]/.test(text))
    throw new ImportError('지원하지 않는 제어 문자가 들어 있습니다.', 'This file contains unsupported control characters.');
  if (extension === '.csv' || extension === '.tsv')
    return { action: 'setTable', cells: parseRows(text, extension === '.csv' ? ',' : '\t') };
  // 마크다운과 HTML은 실행하거나 일부만 변환하지 않고 기호까지 원문으로 저장한다.
  return { action: 'paste', start: 0, end: 0, text, marks: [] };
}
