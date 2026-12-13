import { linkAddress, type Paragraph } from './paragraph';
import type { Operation } from './commands';
import { button, label } from './selection';

function element<K extends keyof HTMLElementTagNameMap>(tag: K, text = '') {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
}

function address(value: string) {
  const raw = value.trim();
  if (!/^https?:\/\/[^/?#]/i.test(raw) || raw.includes('\\')) return;
  return linkAddress(raw);
}

const editLabel = () => label('북마크 편집', 'Edit bookmark');
export function bookmarkView(p: Paragraph, editable: boolean, open: (p: Paragraph) => void) {
  const card = element('div');
  card.className = 'doc-bookmark';
  const url = address(p.marks[0]?.value ?? '');
  if (url) {
    // 사용자가 열기 전에는 외부 페이지나 아이콘을 요청하지 않는다.
    const link = element('a');
    link.href = url;
    link.target = '_blank';
    link.rel = 'noopener noreferrer';
    const icon = element('span', '↗');
    icon.setAttribute('aria-hidden', 'true');
    const title = element('bdi', p.text);
    const domain = element('small', new URL(url).host);
    domain.dir = 'ltr';
    link.append(icon, title, domain);
    link.title = url;
    card.append(link);
  } else card.append(element('span', label('주소를 확인해 주세요.', 'Check the URL.')));
  if (editable) {
    const edit = button(label('편집', 'Edit'), editLabel());
    edit.onclick = () => open(p);
    card.append(edit);
  }
  return card;
}

export function bindBookmarks(
  issue: (p: Paragraph, op: Operation) => boolean | undefined,
  locked: () => boolean,
  signal: AbortSignal,
) {
  let active: { dialog: HTMLDialogElement; dirty: () => boolean; reject: () => void } | undefined;
  function close() {
    active?.dialog.close();
    active?.dialog.remove();
    active = undefined;
  }
  signal.addEventListener('abort', close, { once: true });
  function open(p: Paragraph) {
    if (active || locked() || !p.view.editable || !p.row.isConnected) return;
    const kind = p.row.dataset.kind;
    const original = { title: p.text, url: p.marks[0]?.value ?? '' };
    const dialog = element('dialog');
    dialog.className = 'table-editor image-editor';
    const heading = element('div');
    heading.className = 'table-heading';
    const name = kind === 'bookmark' ? editLabel() : label('웹 북마크 추가', 'Add web bookmark');
    dialog.setAttribute('aria-label', name);
    heading.append(element('h2', name));
    dialog.append(heading);
    function field(caption: string, value: string, hint: string) {
      const wrapper = element('label', caption);
      const input = element('input');
      input.value = value;
      input.placeholder = hint;
      wrapper.append(input);
      dialog.append(wrapper);
      return input;
    }
    const url = field(label('웹 주소', 'Web address'), original.url, 'https://example.org');
    url.inputMode = 'url';
    url.spellcheck = false;
    url.autocomplete = 'off';
    const title = field(
      label('북마크 제목', 'Bookmark title'),
      original.title,
      label('비워 두면 사이트 이름을 사용합니다', 'Defaults to the site hostname'),
    );
    const status = element('p');
    status.setAttribute('role', 'alert');
    const actions = element('div');
    actions.className = 'table-actions';
    const cancel = button(label('취소', 'Cancel'), label('취소', 'Cancel'));
    const save = button(label('저장', 'Save'), label('북마크 저장', 'Save bookmark'));
    actions.append(cancel, save);
    dialog.append(status, actions);
    function wait(busy: boolean) {
      url.disabled = title.disabled = cancel.disabled = save.disabled = busy;
    }
    function reject() {
      wait(false);
      status.textContent = label(
        '저장하지 못했습니다. 입력한 내용을 복사한 뒤 최신 블록을 확인해 주세요.',
        'Could not save. Copy your changes and check the latest block.',
      );
    }
    dialog.oncancel = (event) => {
      event.preventDefault();
      if (!cancel.disabled) close();
    };
    cancel.onclick = close;
    save.onclick = () => {
      const href = address(url.value);
      if (!href) {
        status.textContent = label(
          '로그인 정보가 없는 http:// 또는 https:// 주소를 입력해 주세요.',
          'Enter an HTTP or HTTPS URL without credentials.',
        );
        return url.focus();
      }
      const text = title.value.trim() || new URL(href).hostname;
      if (Array.from(text).length > 300 || /\p{Cc}/u.test(text)) {
        status.textContent = label(
          '제목은 한 줄로 300자까지 입력해 주세요.',
          'Enter up to 300 characters on one line.',
        );
        return title.focus();
      }
      if (
        !p.row.isConnected ||
        p.row.dataset.kind !== kind ||
        p.text !== original.title ||
        (p.marks[0]?.value ?? '') !== original.url ||
        locked()
      )
        return reject();
      if (text === original.title && href === original.url) return close();
      if (!issue(p, { action: 'setBookmark', title: text, url: href })) return reject();
      wait(true);
    };
    dialog.onkeydown = (e) => {
      if (
        e.key === 'Enter' &&
        !e.isComposing &&
        e.keyCode !== 229 &&
        e.target instanceof HTMLInputElement
      ) {
        e.preventDefault();
        save.click();
      }
    };
    active = {
      dialog,
      reject,
      dirty: () => title.value !== original.title || url.value !== original.url,
    };
    document.body.append(dialog);
    dialog.showModal();
  }
  return { open, close, dirty: () => Boolean(active?.dirty()), reject: () => active?.reject() };
}
