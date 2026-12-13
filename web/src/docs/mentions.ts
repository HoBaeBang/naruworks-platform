import { get } from '../api';
import type { Paragraph } from './paragraph';
import type { Operation } from './commands';
import { button, label } from './selection';

type Page = { documentId: string; title: string };

export function bindMentions(
  editor: HTMLElement,
  path: string,
  ordered: () => Paragraph[],
  issue: (p: Paragraph, op: Operation) => void,
  locked: () => boolean,
  signal: AbortSignal,
) {
  let dismiss: (() => void) | undefined;
  function close() {
    dismiss?.();
  }
  function open(p: Paragraph, error = '') {
    if (locked() || !p.view.editable || p.composing || !p.id || p.row.dataset.kind === 'divider')
      return;
    close();
    const { from, to } = p.view.state.selection;
    const text = p.text;
    const current = p.marks.find(
      (m) =>
        ['date', 'page'].includes(m.kind) &&
        m.start <= from - 1 &&
        m.end >= to - 1 &&
        (from !== to || (m.start < from - 1 && from - 1 < m.end)),
    );
    const start = current?.start ?? from - 1,
      end = current?.end ?? to - 1;
    const dialog = document.createElement('dialog');
    dialog.className = 'mention-picker';
    const heading = label('날짜·페이지 멘션', 'Date or page mention');
    dialog.setAttribute('aria-label', heading);
    function element(tag: string, content: string) {
      const el = document.createElement(tag);
      el.textContent = content;
      return el;
    }
    const header = element('header', '');
    const cancel = button('×', label('닫기', 'Close'));
    header.append(element('h2', heading), cancel);
    const status = element('p', error);
    status.setAttribute('role', 'alert');
    const date = document.createElement('input');
    date.type = 'date';
    date.required = true;
    date.max = '9999-12-31';
    date.min = '0001-01-01';
    date.setAttribute('aria-label', label('날짜', 'Date'));
    const today = new Date();
    date.value =
      current?.kind === 'date'
        ? current.value!
        : [
            today.getFullYear(),
            String(today.getMonth() + 1).padStart(2, '0'),
            String(today.getDate()).padStart(2, '0'),
          ].join('-');
    const dateRow = document.createElement('form');
    const insert = button(label('날짜 적용', 'Apply date'), label('날짜 적용', 'Apply date'));
    insert.type = 'submit';
    dateRow.append(date, insert);
    const search = document.createElement('input');
    search.type = 'search';
    search.maxLength = 255;
    search.autocomplete = 'off';
    search.placeholder = label('페이지 제목 검색', 'Search page titles');
    search.setAttribute('aria-label', search.placeholder);
    const list = element('div', '');
    list.className = 'mention-results';
    list.setAttribute('aria-live', 'polite');
    const note = element(
      'p',
      label(
        '현재 제목이 본문에 남습니다. 연결한 페이지는 열람 권한이 있는 사람만 열 수 있습니다.',
        'The current title stays in this text. Only readers with access can open the linked page.',
      ),
    );
    dialog.append(header, status);
    if (start !== end)
      dialog.append(
        element(
          'p',
          label('선택한 내용이 멘션으로 바뀝니다.', 'The mention replaces the selected text.'),
        ),
      );
    dialog.append(
      element('h3', label('날짜', 'Date')),
      dateRow,
      element('h3', label('페이지', 'Page')),
      search,
      list,
      note,
    );
    let request: AbortController | undefined, timer: number | undefined;
    const endDialog = () => {
      clearTimeout(timer);
      request?.abort();
      dialog.close();
      dialog.remove();
      dismiss = undefined;
    };
    dismiss = endDialog;
    const back = () => {
      endDialog();
      if (p.row.isConnected && !p.row.hidden) p.view.focus();
    };
    cancel.onclick = back;
    dialog.oncancel = (e) => {
      e.preventDefault();
      back();
    };
    function submit(op: Operation) {
      if (
        locked() ||
        !p.row.isConnected ||
        p.text !== text ||
        p.row.hidden ||
        !p.view.editable ||
        p.composing
      ) {
        status.textContent = label(
          '문단이 변경되었습니다. 닫고 다시 선택해 주세요.',
          'The paragraph changed. Close and select again.',
        );
        return;
      }
      endDialog();
      issue(p, op);
    }
    dateRow.onsubmit = (e) => {
      e.preventDefault();
      submit({ action: 'mention', kind: 'date', start, end, value: date.value, label: date.value });
    };
    if (current) {
      const clear = button(
        label('멘션 해제', 'Remove mention'),
        label('멘션 해제', 'Remove mention'),
      );
      clear.onclick = () =>
        submit({ action: 'format', kind: current.kind, start, end, remove: true });
      dialog.append(clear);
    }
    async function load() {
      const controller = new AbortController();
      request = controller;
      try {
        const items = await get<Page[]>(
          path + '/mention-targets?q=' + encodeURIComponent(search.value.trim()),
          controller.signal,
        );
        if (controller.signal.aborted) return;
        list.replaceChildren();
        if (!items.length)
          list.textContent = label('연결할 페이지가 없습니다.', 'No matching pages.');
        for (const item of items) {
          const row = button(item.title, item.title);
          row.onclick = () =>
            submit({
              action: 'mention',
              kind: 'page',
              start,
              end,
              value: item.documentId,
              label: item.title,
            });
          list.append(row);
        }
      } catch {
        if (!controller.signal.aborted)
          list.textContent = label('페이지 목록을 불러오지 못했습니다.', 'Unable to load pages.');
      }
    }
    search.oninput = () => {
      request?.abort();
      clearTimeout(timer);
      list.textContent = label('검색 중…', 'Searching…');
      timer = window.setTimeout(load, 180);
    };
    search.onkeydown = (e) => {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        list.querySelector('button')?.focus();
      }
    };
    document.body.append(dialog);
    dialog.showModal();
    search.focus();
    void load();
  }
  editor.addEventListener(
    'keydown',
    (e) => {
      if (
        !(e.metaKey || e.ctrlKey) ||
        !e.shiftKey ||
        e.altKey ||
        e.code !== 'KeyM' ||
        e.isComposing ||
        e.keyCode === 229
      )
        return;
      const p = ordered().find((x) => x.view.dom === e.target);
      if (p && !locked()) {
        e.preventDefault();
        open(p);
      }
    },
    { capture: true, signal },
  );
  signal.addEventListener('abort', close, { once: true });
  return { open, close };
}
