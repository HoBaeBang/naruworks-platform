import type { Paragraph } from './paragraph';
import type { Operation } from './commands';
import { button, label } from './selection';

type Cells = string[][];
const name = () => label('일반 표', 'Simple table');
function dims(cells: Cells) {
  return label(
    `${cells.length}행 · ${cells[0].length}열`,
    `${cells.length} rows · ${cells[0].length} columns`,
  );
}
function node<K extends keyof HTMLElementTagNameMap>(tag: K, cls: string, text = '') {
  const el = document.createElement(tag);
  el.className = cls;
  el.textContent = text;
  return el;
}

export function tableView(
  p: Paragraph,
  editable: boolean,
  open: (p: Paragraph, row?: number, col?: number) => void,
) {
  const cells = p.cells!;
  const box = node('div', 'doc-table');
  const wrap = node('div', 'table-scroll');
  const table = node('table', '');
  table.setAttribute('aria-label', name());
  wrap.append(table);
  box.append(wrap);
  if (editable) {
    box.tabIndex = 0;
    box.setAttribute('role', 'group');
    box.setAttribute('aria-label', name());
    const edit = button(label('표 편집', 'Edit table'), label('표 편집', 'Edit table'));
    edit.onclick = () => open(p);
    const tools = node('div', 'table-caption');
    tools.append(node('span', '', dims(cells)), edit);
    box.append(tools);
  }
  for (const [r, row] of cells.entries()) {
    const tr = table.insertRow();
    for (const [c, value] of row.entries()) {
      const td = node(r === 0 ? 'th' : 'td', '', value);
      if (editable) td.onclick = () => open(p, r, c);
      tr.append(td);
    }
  }
  return box;
}

// 입력 중인 표는 승인된 스냅샷과 분리한다. 다른 탭이 표를 바꾸면 초안을 유지한다.
export function bindTables(
  issue: (p: Paragraph, op: Operation) => void,
  locked: () => boolean,
  signal: AbortSignal,
) {
  let active: { close: () => void; dirty: () => boolean; reject: () => void } | undefined;
  function close() {
    active?.close();
    active = undefined;
  }
  signal.addEventListener('abort', close, { once: true });
  function open(p: Paragraph, row = 0, col = 0) {
    if (
      active ||
      locked() ||
      !p.id ||
      p.composing ||
      !p.view.editable ||
      p.text ||
      !p.row.isConnected
    )
      return;
    const original = JSON.stringify(p.cells);
    const cells: Cells =
      p.cells?.map((r) => r.slice()) ?? Array.from({ length: 3 }, () => Array<string>(3).fill(''));
    const initial = JSON.stringify(cells);
    const dirty = () => JSON.stringify(cells) !== initial;
    const dialog = node('dialog', 'table-editor');
    dialog.setAttribute('aria-label', name());
    const header = node('div', 'table-heading');
    const title = node('h2', '', name());
    const count = node('span', '');
    header.append(title, count);
    const tools = node('div', 'table-controls');
    const grid = node('div', 'table-scroll');
    const actions = node('div', 'table-actions');
    const status = node('p', '');
    status.setAttribute('role', 'alert');
    const save = button(label('표 저장', 'Save table'), label('표 저장', 'Save table'));
    const cancel = button(label('취소', 'Cancel'), label('취소', 'Cancel'));
    actions.append(cancel, save);
    dialog.append(
      header,
      tools,
      grid,
      node(
        'p',
        'table-tip',
        label(
          '첫 행은 제목입니다. 선택한 셀 아래나 오른쪽에 추가합니다.',
          'The first row is the header. Insert below or to the right of the selected cell.',
        ),
      ),
      status,
      actions,
    );
    const addRow = button(label('＋ 행', '＋ Row'), label('행 추가', 'Add row'));
    const addCol = button(label('＋ 열', '＋ Column'), label('열 추가', 'Add column'));
    const delRow = button(label('행 삭제', 'Delete row'), label('행 삭제', 'Delete row'));
    const delCol = button(label('열 삭제', 'Delete column'), label('열 삭제', 'Delete column'));
    tools.append(addRow, addCol, delRow, delCol);
    let saving = false;
    let inputs: HTMLInputElement[][] = [];
    function render() {
      count.textContent = dims(cells);
      addRow.disabled = cells.length >= 100;
      addCol.disabled = cells[0].length >= 20;
      delRow.disabled = cells.length === 1;
      delCol.disabled = cells[0].length === 1;
      const table = node('table', '');
      table.setAttribute('aria-label', label('셀 편집', 'Edit cells'));
      inputs = cells.map((values, r) => {
        const tr = table.insertRow();
        tr.append(node('th', 'row-number', String(r + 1)));
        return values.map((value, c) => {
          const input = node('input', '');
          input.value = value;
          input.autocomplete = 'off';
          input.setAttribute(
            'aria-label',
            label(`${r + 1}행 ${c + 1}열`, `Row ${r + 1} column ${c + 1}`),
          );
          input.oninput = () => {
            cells[r][c] = input.value;
          };
          input.onfocus = () => {
            row = r;
            col = c;
            grid.querySelector('.current')?.classList.remove('current');
            input.classList.add('current');
          };
          input.onkeydown = (e) => {
            if (e.isComposing || e.keyCode === 229) return;
            if (e.key === 'Enter' || e.key === 'ArrowDown' || e.key === 'ArrowUp') {
              e.preventDefault();
              inputs[r + (e.key === 'ArrowUp' || e.shiftKey ? -1 : 1)]?.[c].focus();
            }
          };
          tr.insertCell().append(input);
          return input;
        });
      });
      grid.replaceChildren(table);
      inputs[row][col].focus();
    }
    addRow.onclick = () => {
      cells.splice(++row, 0, Array<string>(cells[0].length).fill(''));
      render();
    };
    addCol.onclick = () => {
      col++;
      for (const line of cells) line.splice(col, 0, '');
      render();
    };
    delRow.onclick = () => {
      if (
        cells[row].some(Boolean) &&
        !window.confirm(label('내용이 있는 행을 삭제할까요?', 'Delete this row and its contents?'))
      )
        return;
      cells.splice(row, 1);
      row = Math.min(row, cells.length - 1);
      render();
    };
    delCol.onclick = () => {
      if (
        cells.some((line) => line[col]) &&
        !window.confirm(
          label('내용이 있는 열을 삭제할까요?', 'Delete this column and its contents?'),
        )
      )
        return;
      for (const line of cells) line.splice(col, 1);
      col = Math.min(col, cells[0].length - 1);
      render();
    };
    function back() {
      if (
        saving ||
        (dirty() && !window.confirm(label('표 변경 사항을 버릴까요?', 'Discard table changes?')))
      )
        return;
      close();
      if (p.row.isConnected && !p.row.hidden) p.focus(0);
    }
    cancel.onclick = back;
    dialog.oncancel = (e) => {
      e.preventDefault();
      back();
    };
    function wait(value: boolean) {
      saving = value;
      grid.inert = value;
      tools.inert = value;
      cancel.disabled = save.disabled = value;
      save.textContent = value ? label('저장 중', 'Saving') : label('표 저장', 'Save table');
    }
    function reject() {
      wait(false);
      status.textContent = label(
        '저장할 수 없습니다. 문서 변경 사항을 확인해 주세요. 입력한 값은 이 창에 남아 있습니다.',
        'Could not save. Check recent document changes. Your draft is still here.',
      );
    }
    save.onclick = () => {
      if (
        locked() ||
        !p.row.isConnected ||
        p.row.hidden ||
        !p.view.editable ||
        p.text ||
        !['table', 'paragraph'].includes(p.row.dataset.kind ?? '') ||
        JSON.stringify(p.cells) !== original
      ) {
        reject();
        return;
      }
      const encoder = new TextEncoder();
      let bytes = 0;
      for (const input of inputs.flat()) {
        const size = encoder.encode(input.value).length;
        if (size > 2048) {
          input.focus();
          status.textContent = label(
            '셀 하나에 최대 2,048바이트까지 입력할 수 있습니다.',
            'Limit each cell to 2,048 bytes.',
          );
          return;
        }
        bytes += size;
      }
      if (bytes > 65536) {
        status.textContent = label(
          '표 전체의 글자 크기가 64KB를 초과했습니다.',
          'Table text exceeds 64 KB.',
        );
        return;
      }
      if (p.cells && !dirty()) {
        back();
        return;
      }
      wait(true);
      issue(p, { action: 'setTable', cells });
    };
    active = {
      close: () => {
        dialog.close();
        dialog.remove();
      },
      dirty,
      reject,
    };
    document.body.append(dialog);
    dialog.showModal();
    render();
  }
  return { open, close, reject: () => active?.reject(), dirty: () => Boolean(active?.dirty()) };
}
