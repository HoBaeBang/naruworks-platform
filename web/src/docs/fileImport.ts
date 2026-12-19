import { fileTypes, ImportError, readImport, type FileOperation } from './importData';
import type { Paragraph } from './paragraph';
import { button, label } from './selection';
import './fileImport.css';

function node<K extends keyof HTMLElementTagNameMap>(tag: K, text = '') {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
}

function preview(op: FileOperation) {
  if (op.action === 'paste') return node('pre', op.text);
  const table = node('table');
  table.setAttribute('aria-label', label('가져올 일반 표', 'Simple table preview'));
  op.cells.forEach((cells, index) => {
    const row = table.insertRow();
    for (const value of cells) row.append(node(index ? 'td' : 'th', value));
  });
  return table;
}

type Submit = (op: FileOperation, signal: AbortSignal, done: (error?: string) => void) => Promise<boolean>;

export function bindFileImport(signal: AbortSignal) {
  let active: { close: () => void; invalidate: () => void } | undefined;
  signal.addEventListener('abort', () => active?.close(), { once: true });

  function open(p: Paragraph, ready: () => boolean, submit: Submit) {
    if (active || signal.aborted) return;
    const controller = new AbortController();
    const dialog = node('dialog');
    dialog.className = 'doc-file-import';
    const title = label('파일 가져오기', 'Import file');
    dialog.setAttribute('aria-label', title);
    const heading = node('h2', title);
    const hint = node('p', label(
      '빈 본문에 텍스트·Markdown 원문 또는 CSV·TSV 일반 표를 넣습니다.',
      'Insert plain text, Markdown source or a CSV/TSV table in the empty paragraph.',
    ));
    const input = node('input');
    input.type = 'file';
    input.accept = fileTypes;
    input.hidden = true;
    const pick = button(label('파일 선택', 'Choose file'), label('파일 선택', 'Choose file'));
    pick.onclick = () => input.click();
    const source = node('div');
    source.className = 'import-source';
    const name = node('bdi', label('UTF-8 · 최대 64 KiB', 'UTF-8 · Up to 64 KiB'));
    source.append(pick, name, input);
    const note = node('p');
    note.setAttribute('role', 'status');
    const content = node('div');
    content.className = 'import-preview';
    content.tabIndex = 0;
    content.setAttribute('role', 'region');
    content.setAttribute('aria-label', label('미리보기', 'Preview'));
    const alert = node('p');
    alert.setAttribute('role', 'alert');
    const actions = node('div');
    actions.className = 'import-actions';
    const cancel = button(label('취소', 'Cancel'), label('취소', 'Cancel'));
    const confirm = button(label('가져오기', 'Import'), label('가져오기', 'Import'));
    confirm.disabled = true;
    actions.append(cancel, confirm);
    dialog.append(heading, hint, source, note, content, alert, actions);

    let operation: FileOperation | undefined;
    let generation = 0;
    let saving = false;
    function close() {
      generation++;
      controller.abort();
      active = undefined;
      dialog.close();
      dialog.remove();
      if (!signal.aborted && p.row.isConnected && !p.row.hidden && p.view.editable)
        p.focus(p.text.length);
    }
    function reset() {
      generation++;
      operation = undefined;
      input.value = '';
      note.textContent = alert.textContent = '';
      content.replaceChildren();
      confirm.disabled = true;
    }
    function invalidate() {
      if (saving) return;
      controller.abort();
      reset();
      pick.disabled = true;
      name.textContent = '';
      alert.textContent = label(
        '문서나 연결 상태가 바뀌었습니다. 저장이 끝나면 빈 본문에서 다시 시작해 주세요.',
        'The document or connection changed. Wait for saving to finish and start again in an empty paragraph.',
      );
      cancel.focus();
    }
    active = { close, invalidate };
    cancel.onclick = close;
    dialog.oncancel = (e) => {
      e.preventDefault();
      close();
    };
    input.onchange = async () => {
      if (pick.disabled) return;
      const files = Array.from(input.files ?? []);
      reset();
      const current = generation;
      if (files.length !== 1) {
        name.textContent = '';
        alert.textContent = label('파일을 한 개만 선택해 주세요.', 'Choose one file.');
        return;
      }
      const file = files[0];
      name.textContent = file.name;
      note.textContent = label('파일 읽는 중…', 'Reading file…');
      try {
        const op = await readImport(file);
        if (generation !== current) return;
        if (!ready()) return invalidate();
        note.textContent = op.action === 'paste'
          ? label('원문 미리보기 · 서식과 링크를 적용하지 않습니다.', 'Source preview · Formatting and links stay as text.')
          : label(
              `일반 표 · ${op.cells.length}행 ${op.cells[0].length}열 · 첫 행은 제목입니다.`,
              `Simple table · ${op.cells.length} rows × ${op.cells[0].length} columns · First row is the header.`,
            );
        content.replaceChildren(preview(op));
        content.scrollTop = content.scrollLeft = 0;
        operation = op;
        confirm.disabled = false;
      } catch (error) {
        if (generation !== current) return;
        note.textContent = '';
        alert.textContent = error instanceof ImportError
          ? label(error.message, error.en)
          : label('파일을 읽을 수 없습니다.', 'Could not read the file.');
      }
    };
    confirm.onclick = async () => {
      if (!operation || confirm.disabled) return;
      if (!ready()) return invalidate();
      pick.disabled = confirm.disabled = true;
      note.textContent = label('편집 권한 확인 중…', 'Checking edit access…');
      const current = generation;
      const accepted = await submit(operation, controller.signal, (error) => {
        if (generation !== current) return;
        if (!error) return close();
        saving = false;
        invalidate();
      });
      if (generation !== current) return;
      if (!accepted) return invalidate();
      saving = true;
      note.textContent = label('저장 중… 창을 닫아도 저장은 계속됩니다.', 'Saving… You can close this window.');
      cancel.textContent = cancel.title = label('닫기', 'Close');
      cancel.setAttribute('aria-label', cancel.title);
      cancel.focus();
    };
    document.body.append(dialog);
    dialog.showModal();
    if (!ready()) {
      invalidate();
      alert.textContent = label(
        '저장하지 않은 변경이나 연결 상태를 확인한 뒤 다시 시작해 주세요.',
        'Check for unsaved changes or connection issues and try again.',
      );
    }
  }

  return { open, invalidate: () => active?.invalidate() };
}
