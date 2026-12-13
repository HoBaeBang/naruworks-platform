import { label } from './selection';

const normalize = (text: string) => text.normalize('NFKC').toLowerCase().replace(/\s+/g, '');

export function slashSearch(
  box: HTMLElement,
  aliases: Map<HTMLButtonElement, string[]>,
  cancel: () => void,
) {
  const field = document.createElement('label');
  field.className = 'slash-field';
  const slash = document.createElement('span');
  slash.textContent = '/';
  const input = document.createElement('input');
  input.type = 'text';
  input.setAttribute('role', 'searchbox');
  input.setAttribute('aria-label', label('블록 검색', 'Search blocks'));
  input.placeholder = label('블록 이름 검색', 'Search by block name');
  input.autocomplete = 'off';
  input.spellcheck = false;
  input.enterKeyHint = 'go';
  field.append(slash, input);

  const menu = document.createElement('div');
  menu.className = 'slash-results';
  menu.id = 'slash-' + crypto.randomUUID();
  menu.setAttribute('role', 'menu');
  menu.setAttribute('aria-label', label('블록 명령', 'Block commands'));
  input.setAttribute('aria-controls', menu.id);
  const original = Array.from(box.children);
  menu.append(...original);
  const empty = document.createElement('span');
  empty.setAttribute('role', 'status');
  empty.className = 'slash-empty';
  box.setAttribute('role', 'group');
  box.classList.add('slash-menu');
  box.append(field, menu, empty);

  const commands = [...aliases].map(([button, names], index) => {
    button.id = menu.id + '-' + index;
    button.tabIndex = -1;
    return { button, terms: names.map(normalize) };
  });
  let active: HTMLButtonElement | undefined;
  let enabled: HTMLButtonElement[] = [];
  function highlight(next?: HTMLButtonElement) {
    active?.removeAttribute('data-active');
    active = next;
    if (!active) {
      input.removeAttribute('aria-activedescendant');
      return;
    }
    active.dataset.active = 'true';
    input.setAttribute('aria-activedescendant', active.id);
    const top = active.offsetTop;
    if (top < menu.scrollTop) menu.scrollTop = top;
    else if (top + active.offsetHeight > menu.scrollTop + menu.clientHeight)
      menu.scrollTop = top + active.offsetHeight - menu.clientHeight;
  }
  function filter() {
    const query = normalize(input.value);
    const score = (text: string) =>
      text === query ? 0 : text.startsWith(query) ? 1 : text.includes(query) ? 2 : 3;
    const matches = commands
      .map(({ button, terms }) => ({ button, rank: Math.min(...terms.map(score)) }))
      .filter(({ rank }) => rank < 3)
      .sort((a, b) => a.rank - b.rank)
      .map(({ button }) => button);
    menu.classList.toggle('filtered', !!query);
    menu.replaceChildren(...(query ? matches : original));
    empty.textContent = matches.length
      ? ''
      : label('일치하는 블록이 없습니다.', 'No matching blocks.');
    enabled = matches.filter((button) => !button.disabled);
    menu.scrollTop = 0;
    highlight(enabled[0]);
  }
  input.oninput = filter;
  input.onkeydown = (e) => {
    e.stopPropagation();
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Escape' || (e.key === 'Backspace' && !input.value)) {
      e.preventDefault();
      cancel();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      active?.click();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (!active) return;
      const index = enabled.indexOf(active) + (e.key === 'ArrowDown' ? 1 : -1);
      highlight(enabled[(index + enabled.length) % enabled.length]);
    }
  };
  filter();
  input.focus({ preventScroll: true });
}
