import { ApiError, change } from '../api';

export type Skipped = { relativePath: string; reason: string };
type Result = { uploadedCount: number; skipped: Skipped[] };
export const maxSize = 1024 ** 3;

async function splitFile(
  session: string,
  parentId: string | null,
  file: File,
  signal: AbortSignal,
) {
  const root = '/drive/uploads/sessions';
  const start = await change(session, root, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      parentId,
      name: file.name,
      mimeType: file.type || 'application/octet-stream',
      expectedSizeBytes: file.size,
    }),
    signal,
  });
  const { uploadId } = await start.json();
  const path = root + '/' + encodeURIComponent(uploadId);
  try {
    const chunk = 32 * 1024 ** 2;
    for (let offset = 0, part = 1; offset < file.size; offset += chunk, part++) {
      await change(session, path + '/parts/' + part, {
        method: 'PUT',
        signal,
        body: file.slice(offset, offset + chunk),
      });
    }
    await change(session, path + '/complete', { method: 'POST', signal });
  } catch (error) {
    // 정리 요청은 취소된 신호를 재사용하지 않는다.
    try {
      await change(session, path, { method: 'DELETE' });
    } catch (cleanup) {
      // 취소보다 먼저 파일 확정이 끝난 경우에만 서버가 취소를 409로 거절한다.
      if (
        cleanup instanceof ApiError &&
        cleanup.status === 409 &&
        cleanup.code === 'UPLOAD_SESSION_CLOSED'
      )
        return;
    }
    throw error;
  }
}

export async function upload(
  session: string,
  parentId: string | null,
  files: File[],
  folder: boolean,
  signal: AbortSignal,
): Promise<Result> {
  const body = new FormData();
  const skipped: Skipped[] = [];
  if (parentId) body.append('parentId', parentId);
  for (const file of files) {
    const path = folder ? file.webkitRelativePath : file.name;
    if (!file.size || file.size > maxSize) {
      skipped.push({ relativePath: path, reason: file.size ? 'FILE_TOO_LARGE' : 'EMPTY_FILE' });
      continue;
    }
    if (folder) body.append('relativePath', path);
    body.append(folder ? 'files' : 'file', file, file.name);
  }
  if (skipped.length === files.length) return { skipped, uploadedCount: 0 };
  if (folder) {
    const response = await change(session, '/drive/uploads/folder', {
      method: 'POST',
      body,
      signal,
    });
    const result: Result = await response.json();
    return { ...result, skipped: [...skipped, ...result.skipped] };
  }
  try {
    await change(session, '/drive/uploads/file', { method: 'POST', body, signal });
  } catch (error) {
    // 유효한 단일 파일이 프록시의 본문 크기 제한으로 거절된 경우에만 분할 전송한다.
    if (!(error instanceof ApiError && error.status === 413 && error.code === 'UNAVAILABLE'))
      throw error;
    await splitFile(session, parentId, files[0], signal);
  }
  return { skipped, uploadedCount: 1 };
}
