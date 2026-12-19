import { ImportError } from './importData';

function checkHeaders(headers: string[], file: boolean) {
  const seen = new Set<string>();
  for (const [index, value] of headers.entries()) {
    // 공백과 한글 조합 차이만 있는 제목은 구분하기 어렵다. 실제 셀 값은 바꾸지 않는다.
    const key = value.trim().normalize('NFC');
    if (!key || seen.has(key))
      throw new ImportError(
        `${file ? '파일' : '기존 표'}의 ${index + 1}열 제목이 비어 있거나 중복됩니다. 열마다 다른 제목을 사용해 주세요.`,
        `Column ${index + 1} in the ${file ? 'file' : 'table'} has a blank or duplicate header. Use distinct headers.`,
      );
    seen.add(key);
  }
}

// 기존 표와 파일은 각각 서버와 readImport에서 크기와 행 모양을 검증한 값이다.
export function planAppend(original: string[][], file: string[][], header: boolean) {
  const columns = original[0];
  checkHeaders(columns, false);
  if (header) checkHeaders(file[0], true);
  const rows = header ? file.slice(1) : file;
  if (!rows.length)
    throw new ImportError('제목 아래에 추가할 행이 없습니다.', 'There are no rows below the header.');
  if (file[0].length > columns.length)
    throw new ImportError(
      '파일 열이 더 많습니다. 먼저 일반 표에 열을 추가해 주세요.',
      'The file has more columns. Add columns to the table first.',
    );
  if (original.length + rows.length > 100)
    throw new ImportError(
      `기존 ${original.length}행과 추가할 ${rows.length}행을 합치면 100행을 넘습니다.`,
      'The result exceeds 100 rows including the header.',
    );
  const encoder = new TextEncoder();
  let bytes = 0;
  for (const row of [...original, ...rows])
    for (const value of row) bytes += encoder.encode(value).length;
  if (bytes > 65536)
    throw new ImportError(
      '추가 후 표가 65,536바이트를 넘습니다. 파일을 줄여 주세요.',
      'The result exceeds 65,536 bytes. Use a smaller file.',
    );

  return {
    // 제목이 정확히 일치하는 열만 제안한다. 열 순서로 추정하지 않는다.
    targets: file[0].map((name) => header ? columns.indexOf(name) : -1),
    append(targets: number[]) {
      if (targets.length !== file[0].length ||
          targets.some((n) => !Number.isInteger(n) || n < 0 || n >= columns.length))
        throw new ImportError('모든 파일 열의 대상 열을 선택해 주세요.', 'Choose a target for each file column.');
      if (new Set(targets).size !== targets.length)
        throw new ImportError('같은 대상 열을 두 번 선택할 수 없습니다.', 'Choose a different target for each column.');
      const added = rows.map((row) => {
        const result = columns.map(() => '');
        row.forEach((value, i) => { result[targets[i]] = value; });
        return result;
      });
      return [...original, ...added];
    },
  };
}
