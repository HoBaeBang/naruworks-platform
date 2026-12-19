import { planAppend } from './tableImport';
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

function mapColumns(
  controls: HTMLFieldSetElement,
  original: string[][],
  file: string[][],
  update: (result?: string[][] | ImportError | null) => void,
) {
  const first = node('label', label('파일 첫 행', 'First file row'));
  const mode = node('select');
  mode.append(
    new Option(label('처리 방법 선택', 'Choose how to use it'), ''),
    new Option(label('열 제목으로 사용', 'Use as headers'), 'header'),
    new Option(label('데이터로 추가', 'Append as data'), 'data'),
  );
  first.append(mode);
  const list = node('div');
  list.className = 'import-columns';
  controls.append(first, list);
  update(null);

  function check(run: () => void) {
    try {
      run();
    } catch (error) {
      if (!(error instanceof ImportError)) throw error;
      update(error);
    }
  }
  mode.onchange = () => {
    list.replaceChildren();
    if (!mode.value) return update(null);
    check(() => {
      const header = mode.value === 'header';
      const { targets, append } = planAppend(original, file, header);
      for (const [i, value] of file[0].entries()) {
        const pair = node('label');
        const from = node('bdi', label(`${i + 1}열`, `Col. ${i + 1}`) + ' · ' +
          (value || label('빈 값', 'Empty')));
        from.title = from.textContent ?? '';
        const arrow = node('span', '→');
        arrow.setAttribute('aria-hidden', 'true');
        const select = node('select');
        select.setAttribute('aria-label', label(
          `파일 ${i + 1}열의 대상 열 · ${value}`, `Target for file column ${i + 1} · ${value}`,
        ));
        select.append(new Option(label('대상 열 선택', 'Choose column'), '-1'));
        original[0].forEach((name, j) => select.append(new Option(`${j + 1} · ${name}`, String(j))));
        select.value = String(targets[i]);
        select.onchange = () => {
          targets[i] = Number(select.value);
          check(() => update(append(targets)));
        };
        pair.append(from, arrow, select);
        list.append(pair);
      }
      if (targets.includes(-1)) update();
      else update(append(targets));
    });
  };
}

type Submit = (op: FileOperation, signal: AbortSignal, done: (error?: string) => void) => Promise<boolean>;

export function bindFileImport(signal: AbortSignal) {
  let active: { close: () => void; invalidate: () => void } | undefined;
  signal.addEventListener('abort', () => active?.close(), { once: true });

  function open(p: Paragraph, original: string[][] | undefined, ready: () => boolean, submit: Submit) {
    if (active || signal.aborted) return;
    const controller = new AbortController();
    const dialog = node('dialog');
    dialog.className = 'doc-file-import';
    const title = original
      ? label('파일에서 행 추가', 'Append rows from file')
      : label('파일 가져오기', 'Import file');
    dialog.setAttribute('aria-label', title);
    const heading = node('h2', title);
    const hint = node('p', original ? label(
      'CSV·TSV의 각 열을 연결해 표 끝에 행을 추가합니다. 연결하지 않은 표의 열은 새 행에서 비워 둡니다.',
      'Map every CSV or TSV column to append rows. Unmapped table columns stay blank in new rows.',
    ) : label(
      '빈 본문에 텍스트·Markdown 원문 또는 CSV·TSV 일반 표를 넣습니다.',
      'Insert plain text, Markdown source or a CSV/TSV table in the empty paragraph.',
    ));
    const input = node('input');
    input.type = 'file';
    input.accept = original ? '.csv,.tsv' : fileTypes;
    input.hidden = true;
    const pick = button(label('파일 선택', 'Choose file'), label('파일 선택', 'Choose file'));
    pick.onclick = () => input.click();
    const source = node('div');
    source.className = 'import-source';
    const name = node('bdi', label('UTF-8 · 최대 64 KiB', 'UTF-8 · Up to 64 KiB'));
    source.append(pick, name, input);
    const controls = node('fieldset');
    controls.className = 'import-mapping';
    controls.setAttribute('aria-label', label('열 연결', 'Column mapping'));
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
    const action = original ? label('행 추가', 'Append rows') : label('가져오기', 'Import');
    const confirm = button(action, action);
    confirm.disabled = true;
    actions.append(cancel, confirm);
    dialog.append(heading, hint, source, controls, alert, note, content, actions);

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
      controls.replaceChildren();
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
        '문서나 연결 상태가 바뀌었습니다. 저장이 끝나면 최신 내용을 확인하고 다시 시작해 주세요.',
        'The document or connection changed. Wait for saving to finish and check the latest content before trying again.',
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
        if (original) {
          if (op.action !== 'setTable')
            throw new ImportError('일반 표에는 CSV·TSV 파일만 추가할 수 있습니다.', 'Choose a CSV or TSV file.');
          const raw = preview(op);
          raw.setAttribute('aria-label', label('파일 원문', 'Original file'));
          mapColumns(controls, original, op.cells, (result) => {
            if (generation !== current || controls.disabled) return;
            const valid = Array.isArray(result);
            operation = valid ? { action: 'setTable', cells: result } : undefined;
            confirm.disabled = !valid;
            alert.textContent = result instanceof ImportError ? label(result.message, result.en) : '';
            if (valid) {
              const added = result.slice(original.length);
              note.textContent = label(
                `추가할 ${added.length}행 미리보기 · 기존 ${original.length}행 유지 · 총 ${result.length}행`,
                `Preview of ${added.length} new rows · Keep ${original.length} rows · ${result.length} total`,
              );
              content.replaceChildren(preview({ action: 'setTable', cells: [original[0], ...added] }));
            } else {
              note.textContent = result === null
                ? label('파일 원문 · 첫 행의 처리 방법을 선택해 주세요.', 'Original file · Choose how to use the first row.')
                : result instanceof ImportError
                  ? label('파일 원문', 'Original file')
                  : label('파일 원문 · 각 열의 대상을 선택해 주세요.', 'Original file · Choose a target for each column.');
              content.replaceChildren(raw);
            }
            content.scrollTop = content.scrollLeft = 0;
          });
          return;
        }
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
      controls.disabled = pick.disabled = confirm.disabled = true;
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
