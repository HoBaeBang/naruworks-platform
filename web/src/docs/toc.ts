import type { Paragraph } from './paragraph';
import { label } from './selection';

export function tocView(editable: boolean) {
  const nav = document.createElement('nav');
  nav.className = 'doc-toc';
  nav.tabIndex = editable ? 0 : -1;
  const title = document.createElement('strong');
  title.textContent = label('목차', 'Table of contents');
  nav.setAttribute('aria-label', title.textContent);
  const empty = document.createElement('p');
  empty.textContent = label(
    '문서에 제목 1~4를 추가하면 여기에 표시됩니다.',
    'Headings 1–4 in this document will appear here.',
  );
  nav.append(title, empty, document.createElement('div'));
  return nav;
}

// 제목을 수정해도 버튼을 유지해 다른 탭에서 탐색 중인 사용자의 초점을 보존한다.
export function updateToc(nav: HTMLElement, headings: Paragraph[], jump: (id: string) => void) {
  nav.querySelector('p')!.hidden = !!headings.length;
  const list = nav.querySelector('div')!;
  const links = new Map([...nav.querySelectorAll('button')].map((el) => [el.dataset.target, el]));
  const focused = document.activeElement;
  for (const [index, p] of headings.entries()) {
    const level = p.row.dataset.kind!.slice(-1);
    let item = links.get(p.id);
    if (!item) {
      item = document.createElement('button');
      item.type = 'button';
      item.dataset.target = p.id;
      item.onclick = () => jump(p.id);
      item.append(document.createElement('span'), document.createElement('bdi'));
    }
    links.delete(p.id);
    const text = p.text.trim() || label('제목 없음', 'Untitled');
    if (item.dataset.level !== level || item.lastChild!.textContent !== text) {
      item.dataset.level = level;
      item.style.setProperty('--level', level);
      item.firstChild!.textContent = 'H' + level;
      item.lastChild!.textContent = text;
      item.setAttribute('aria-label', label('제목 ', 'Heading ') + level + ', ' + text);
    }
    const next = list.children.item(index);
    if (next !== item) list.insertBefore(item, next);
    if (focused === item && document.activeElement !== item) item.focus({ preventScroll: true });
  }
  for (const old of links.values()) {
    if (old === focused) nav.focus({ preventScroll: true });
    old.remove();
  }
}
