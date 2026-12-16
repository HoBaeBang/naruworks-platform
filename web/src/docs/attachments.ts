import { change } from '../api';
import { button, label } from './selection';
import { isLayout, type Paragraph } from './paragraph';

export type Attachment = {
  pdf?: boolean;
  id: string;
  name: string;
  size: number;
  mime: string;
  sha256: string;
};
export type Attach = { action: 'attach'; file: File; controller: AbortController };

export class AttachmentDenied extends Error {}

export async function fetchAttachment(
  file: Attachment, path: string, signal: AbortSignal, cell?: { rowId: string; propertyId: string },
) {
  const suffix = cell ? '?' + new URLSearchParams(cell).toString() : '';
  const response = await fetch('/api/v1' + path + '/attachments/' + encodeURIComponent(file.id) + suffix, {
    signal,
    cache: 'no-store',
  });
  if ([401, 403, 404].includes(response.status)) throw new AttachmentDenied();
  if (!response.ok || response.headers.get('content-type') !== 'application/octet-stream')
    throw new Error();
  const blob = await response.blob();
  if (blob.size !== file.size) throw new Error();
  return blob;
}

export function attachmentView(
  file: Attachment,
  path: string,
  signal: AbortSignal,
  compact = false,
  denied?: () => void,
) {
  const download = label('다운로드', 'Download');
  const card = button('', file.name + ' ' + download);
  const action = document.createElement('span');
  action.textContent = download;
  action.setAttribute('aria-live', 'polite');
  if (compact) {
    card.className = 'image-download';
    card.append(action);
  } else {
    card.className = 'doc-attachment';
    const badge = document.createElement('span');
    const ext = file.name.split('.').pop() ?? '';
    badge.textContent =
      file.name.includes('.') && /^[a-z0-9]{1,5}$/i.test(ext) ? ext.toUpperCase() : 'FILE';
    const name = document.createElement('bdi');
    name.textContent = file.name;
    const size = document.createElement('small');
    size.textContent =
      file.size < 1024
        ? file.size + ' B'
        : file.size < 1048576
          ? (file.size / 1024).toFixed(1) + ' KB'
          : (file.size / 1048576).toFixed(1) + ' MB';
    card.append(badge, name, size, action);
  }
  card.onclick = async () => {
    card.disabled = true;
    action.textContent = label('받는 중', 'Saving');
    try {
      const blob = await fetchAttachment(file, path, signal);
      if (signal.aborted || !card.isConnected) return;
      const a = document.createElement('a');
      a.download = file.name;
      a.href = URL.createObjectURL(blob);
      a.click();
      window.setTimeout(() => URL.revokeObjectURL(a.href), 30000);
      action.textContent = download;
    } catch (error) {
      if (error instanceof AttachmentDenied) denied?.();
      action.textContent = label('파일 또는 권한 확인', 'Check file or access');
    } finally {
      card.disabled = false;
    }
  };
  return card;
}

export function upload(
  session: string,
  path: string,
  query: string,
  op: { file: File; controller?: AbortController },
  signal: AbortSignal,
) {
  const form = new FormData();
  form.append('file', op.file);
  return change(session, path + '/attachments?' + query, {
    method: 'POST',
    body: form,
    signal: op.controller ? AbortSignal.any([signal, op.controller.signal]) : signal,
  });
}

export function bindAttachments(
  editor: HTMLElement,
  ordered: () => Paragraph[],
  issue: (p: Paragraph, op: Attach) => boolean | undefined,
  locked: () => boolean,
  signal: AbortSignal,
) {
  let target: Paragraph | undefined;
  let notice: HTMLDivElement | undefined;
  function clear() {
    notice?.remove();
    notice = undefined;
  }
  function show(p: Paragraph, text: string, error = true) {
    clear();
    notice = document.createElement('div');
    notice.className = 'attachment-status';
    notice.setAttribute('role', error ? 'alert' : 'status');
    notice.textContent = text;
    p.row.append(notice);
    return notice;
  }
  function add(p: Paragraph, files: FileList | null) {
    if (!p.row.isConnected || signal.aborted || !p.view.editable || locked()) return;
    if (files?.length !== 1)
      return show(p, label('파일을 한 번에 하나씩 첨부해 주세요.', 'Attach one file at a time.'));
    const file = files[0];
    if (!file.size || file.size > 10 * 1024 * 1024)
      return show(
        p,
        label(
          '빈 파일은 첨부할 수 없습니다. 파일 크기는 10 MiB 이하여야 합니다.',
          'Choose a non-empty file up to 10 MiB.',
        ),
      );
    const controller = new AbortController();
    if (!issue(p, { action: 'attach', file, controller })) return;
    const status = show(p, label('업로드 중 · ', 'Uploading · ') + file.name, false);
    const cancel = button(label('취소', 'Cancel'), label('업로드 취소', 'Cancel upload'));
    cancel.onclick = () => controller.abort();
    status.append(cancel);
  }
  function reset() {
    target?.row.classList.remove('file-target');
    target = undefined;
  }
  // 내부 블록 정렬이나 텍스트 드래그는 기존 처리기에 맡긴다.
  for (const type of ['dragover', 'drop'] as const)
    editor.addEventListener(
      type,
      (e) => {
        const data = e.dataTransfer;
        if (!data?.types.includes('Files')) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        reset();
        const list = ordered().filter((p) => !p.row.hidden);
        const p = list.find((p) => p.row.contains(e.target as Node)) ?? list.at(-1);
        if (!p || p.row.dataset.kind==='synced' || isLayout(p.row.dataset.kind) || locked() || !p.view.editable) {
          data.dropEffect = 'none';
          return;
        }
        if (type === 'drop') add(p, data.files);
        else {
          data.dropEffect = 'copy';
          target = p;
          p.row.classList.add('file-target');
        }
      },
      { capture: true, signal },
    );
  editor.addEventListener(
    'dragleave',
    (e) => {
      if (!editor.contains(e.relatedTarget as Node | null)) reset();
    },
    { signal },
  );
  signal.addEventListener('abort', clear, { once: true });
  return {
    pick(p: Paragraph, accept = '') {
      const input = document.createElement('input');
      input.type = 'file';
      input.accept = accept;
      input.onchange = () => add(p, input.files);
      input.click();
    },
    clear,
    reject(p: Paragraph, cancelled: boolean, conflict: boolean) {
      if (cancelled)
        show(
          p,
          label(
            '전송을 중단했습니다. 저장 여부를 확인해 주세요.',
            'Transfer stopped. Check whether the file was saved.',
          ),
        );
      else if (conflict)
        show(
          p,
          label(
            '문서가 변경되었습니다. 다시 첨부해 주세요.',
            'The document changed. Attach the file again.',
          ),
        );
      else
        show(
          p,
          label(
            '파일 이름과 용량을 확인해 주세요. 문서당 32 MiB까지 첨부할 수 있습니다.',
            'Check the file name and size. Up to 32 MiB per document.',
          ),
        );
    },
  };
}
