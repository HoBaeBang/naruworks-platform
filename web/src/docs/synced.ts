import { difference, type Paragraph } from './paragraph';
import type { Operation } from './commands';
import { button, label } from './selection';
import './synced.css';

export type Synced = { id: string; pageId: string | null; editable: boolean };
export type SyncOperation =
  | { action: 'linkSynced' | 'detachSynced'; source: string }
  | { action: 'editSynced'; source: string; start: number; end: number; text: string };

// 같은 탭에서 페이지를 오갈 때 문단의 ID만 기억한다. 원문과 서식은 보관하지 않는다.
function slot(doc: string) {
  return 'naru-sync:' + doc;
}
export function remember(doc: string, p: Paragraph) {
  sessionStorage.setItem(slot(doc), p.id);
  const note = document.createElement('small');
  note.className = 'sync-note';
  note.setAttribute('role', 'status');
  note.textContent = label(
    '원본을 선택했습니다. 빈 문단에서 동기화 연결을 선택하세요.',
    'Source selected. Choose Link synced block in an empty paragraph.',
  );
  p.row.append(note);
  setTimeout(() => note.remove(), 5000);
}
export function remembered(doc: string) {
  return sessionStorage.getItem(slot(doc)) ?? '';
}

export function syncedView(
  p: Paragraph,
  editable: boolean,
  issue: (p: Paragraph, op: Operation) => void,
  locked: () => boolean,
) {
  const card = document.createElement('aside');
  card.className = 'doc-synced';
  card.tabIndex = -1;
  const source = p.synced;
  if (!source) {
    card.textContent = label(
      '연결 중단 · 원본 문단을 열 수 없습니다.',
      'Disconnected · Source paragraph unavailable.',
    );
    p.syncDraft = undefined;
    return card;
  }
  const header = document.createElement('div');
  header.className = 'sync-header';
  const state = document.createElement('strong');
  state.textContent = label('동기화 중', 'Synced');
  const link = document.createElement('a');
  link.textContent = label('원본 · ', 'Source · ') + source.title + '\u00a0↗';
  link.href = source.href;
  link.target = '_blank';
  link.rel = 'noopener';
  header.append(state, link);
  const display = document.createElement('div');
  display.className = 'sync-text';
  for (const child of p.view.dom.childNodes) display.append(child.cloneNode(true));
  if (!p.text) display.textContent = label('빈 문단', 'Empty paragraph');
  card.append(header, display);
  if (!editable || !source.editable) {
    p.syncDraft = undefined;
    return card;
  }
  const edit = button(
    label('본문 편집', 'Edit text'),
    label('동기화 본문 편집', 'Edit synced text'),
  );
  const detach = button(
    label('연결 해제', 'Detach'),
    label('동기화 연결 해제', 'Detach synced block'),
  );
  header.append(edit);
  if (source.detachable) header.append(detach);
  detach.onclick = () => {
    if (!locked()) issue(p, { action: 'detachSynced', source: source.id });
  };
  edit.onclick = () => {
    if (locked() || !card.isConnected) return;
    p.syncDraft = { original: p.text, value: p.text, source: source.id };
    open();
  };
  function open() {
    const draft = p.syncDraft!;
    const area = document.createElement('textarea');
    area.value = draft.value;
    area.rows = 3;
    area.setAttribute('aria-label', label('동기화 본문', 'Synced text'));
    area.oninput = () => {
      area.setCustomValidity('');
      draft.value = area.value;
    };
    const save = button(label('저장', 'Save'), label('동기화 본문 저장', 'Save synced text'));
    const cancel = button(label('취소', 'Cancel'), label('본문 편집 취소', 'Cancel text edit'));
    const close = () => {
      p.syncDraft = undefined;
      display.hidden = false;
      card.replaceChildren(header, display);
      edit.hidden = detach.hidden = false;
      edit.focus();
    };
    cancel.onclick = close;
    area.onkeydown = (e) => {
      if (e.key === 'Escape' && !e.isComposing) close();
    };
    save.onclick = () => {
      if (locked() || draft.original !== p.text || !card.isConnected) return;
      if (draft.value === p.text) return close();
      if (new TextEncoder().encode(draft.value).length > 65536) {
        area.setCustomValidity(
          label('문단은 64 KiB 이하여야 합니다.', 'Keep the paragraph within 64 KiB.'),
        );
        area.reportValidity();
        return;
      }
      const { range, text } = difference(p.text, draft.value);
      issue(p, { action: 'editSynced', source: draft.source, ...range, text });
      area.readOnly = true;
      save.disabled = cancel.disabled = true;
    };
    edit.hidden = detach.hidden = true;
    card.append(area, save, cancel);
    if (draft.original !== p.text) {
      save.disabled = true;
      area.readOnly = true;
      const warning = document.createElement('p');
      warning.setAttribute('role', 'alert');
      warning.textContent = label(
        '원본이 변경되어 초안을 저장하지 않았습니다.',
        'The source changed. Your draft was not saved.',
      );
      card.append(warning);
    } else display.hidden = true;

    area.focus();
  }
  if (p.syncDraft?.source === source.id) open();
  return card;
}
