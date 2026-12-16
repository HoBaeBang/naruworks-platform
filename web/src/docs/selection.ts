import type { Paragraph } from './paragraph';

export type Batch = {
  action: 'batch';
  ids: string[];
  command: 'up' | 'down' | 'duplicate' | 'delete';
};

export function label(ko: string, en: string) {
  return document.documentElement.lang === 'en' ? en : ko;
}
export function button(text: string, name: string) {
  const el = document.createElement('button');
  el.type = 'button';
  el.textContent = text;
  el.setAttribute('aria-label', name);
  el.title = name;
  return el;
}

// 상위 블록과 함께 이동할 자식은 경계 판정에서 제외한다.
function moveLimits(list: Paragraph[], selected: Set<Paragraph>) {
  const covered = new Set<string>();
  const roots = new Set<Paragraph>();
  const first = new Map<string | null, Paragraph>(),
    last = new Map<string | null, Paragraph>();
  for (const p of list) {
    if (!first.has(p.parentId)) first.set(p.parentId, p);
    last.set(p.parentId, p);
    if (p.parentId && covered.has(p.parentId)) covered.add(p.id);
    else if (selected.has(p)) {
      roots.add(p);
      covered.add(p.id);
    }
  }
  return {
    up: [...first.values()].some((p) => roots.has(p)),
    down: [...last.values()].some((p) => roots.has(p)),
  };
}

export function blockSelection(
  editor: HTMLElement,
  ordered: () => Paragraph[],
  issue: (p: Paragraph, op: Batch) => void,
  locked: () => boolean,
  format: (rows: Paragraph[]) => void,
) {
  const selected = new Set<Paragraph>();
  const bar = document.createElement('div');
  bar.className = 'selection-bar';
  bar.setAttribute('role', 'group');
  bar.setAttribute('aria-label', label('선택한 블록 편집', 'Edit selected blocks'));
  let anchor: Paragraph | undefined;
  let confirming = false;
  const handle = (p: Paragraph) => p.row.querySelector<HTMLButtonElement>('.block-handle')!;

  function reset() {
    if (!selected.size && !bar.isConnected) return;
    bar.remove();
    bar.replaceChildren();
    selected.clear();
    anchor = undefined;
    confirming = false;
    editor.classList.remove('selecting');
    document.removeEventListener('pointerdown', outside, true);
    document.removeEventListener('focusin', outside, true);
    document.removeEventListener('keydown', shortcuts, true);
    for (const p of ordered()) {
      p.row.classList.remove('picked');
      const el = handle(p);
      el.draggable = true;
      el.removeAttribute('aria-pressed');
      el.setAttribute('aria-haspopup', 'menu');
      el.setAttribute('aria-expanded', 'false');
      el.title = label('블록 메뉴', 'Block menu');
      el.setAttribute('aria-label', el.title);
    }
  }

  function outside(e: Event) {
    if (!(e.target instanceof Element)) return;
    if (bar.contains(e.target) || (editor.contains(e.target) && e.target.closest('.block-handle')))
      return;
    reset();
  }

  function shortcuts(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (e.key === 'Tab') {
      const firstButton = bar.querySelector<HTMLButtonElement>('button:enabled');
      if (!e.shiftKey && e.target instanceof Element && e.target.matches('.block-handle')) {
        e.preventDefault();
        firstButton?.focus();
      } else if (e.shiftKey && e.target === firstButton && anchor) {
        e.preventDefault();
        handle(anchor).focus();
      }
      return;
    }
    if (e.key !== 'Escape') return;
    e.preventDefault();
    if (confirming) {
      render();
      bar.querySelector<HTMLButtonElement>('[data-action="delete"]')?.focus();
    } else {
      const first = selected.values().next().value;
      reset();
      first?.view.focus();
    }
  }

  function render(confirm = false) {
    confirming = confirm;
    const list = ordered();
    const chosen = list.filter((p) => selected.has(p));
    const count = chosen.length;
    if (!count) return reset();
    editor.classList.add('selecting');
    document.addEventListener('pointerdown', outside, true);
    document.addEventListener('focusin', outside, true);
    document.addEventListener('keydown', shortcuts, true);
    for (const [i, p] of list.entries()) {
      const el = handle(p);
      p.row.classList.toggle('picked', selected.has(p));
      el.draggable = false;
      el.removeAttribute('aria-haspopup');
      el.removeAttribute('aria-expanded');
      el.setAttribute('aria-pressed', String(selected.has(p)));
      el.title = label(`블록 ${i + 1} 선택`, `Select block ${i + 1}`);
      el.setAttribute('aria-label', el.title);
    }
    const status = document.createElement('strong');
    status.setAttribute('aria-live', 'polite');
    status.textContent = confirm
      ? label(`블록 ${count}개를 삭제할까요?`, `Delete ${count} blocks?`)
      : label(`${count}개 선택`, `${count} selected`);
    bar.replaceChildren(status);
    if (!bar.isConnected) editor.append(bar);
    function action(command: Batch['command'], text: string, name: string, disabled = false) {
      const el = button(text, name);
      el.dataset.action = command;
      el.disabled = disabled;
      el.onclick = () => {
        if (locked() || ordered().some((p) => p.composing)) return;
        if (command === 'delete' && !confirm) {
          render(true);
          bar.querySelector('button')?.focus();
          return;
        }
        issue(chosen[0], { action: 'batch', ids: chosen.map((p) => p.id), command });
      };
      bar.append(el);
    }
    if (confirm) {
      const cancel = button(label('취소', 'Cancel'), label('삭제 취소', 'Cancel deletion'));
      cancel.onclick = () => {
        render();
        bar.querySelector<HTMLButtonElement>('[data-action="delete"]')?.focus();
      };
      bar.append(cancel);
      action('delete', label('삭제', 'Delete'), label('삭제 확인', 'Confirm deletion'));
      return;
    }
    const limits = moveLimits(list, selected);
    action('up', '↑', label('선택 블록 위로 이동', 'Move selection up'), limits.up);
    action('down', '↓', label('선택 블록 아래로 이동', 'Move selection down'), limits.down);
    const paragraphs = chosen.filter((p) => !p.leaf && p.text);
    if (paragraphs.length) {
      const style = button(
        label('서식', 'Style'),
        label('선택 문단 서식', 'Format selected paragraphs'),
      );
      style.onclick = () => {
        if (locked() || ordered().some((p) => p.composing)) return;
        reset();
        format(paragraphs);
      };
      bar.append(style);
    }
    action('duplicate', label('복제', 'Copy'), label('선택 블록 복제', 'Duplicate selection'));
    action(
      'delete',
      label('삭제', 'Delete'),
      label('선택 블록 삭제', 'Delete selection'),
      count === list.length ||
        chosen.some(
          (p) =>
            p.depth === 2 &&
            p.row.closest('.layout-panel') &&
            list.every((row) => row.parentId !== p.parentId || selected.has(row)),
        ),
    );
    const done = button('×', label('선택 해제', 'Clear selection'));
    done.onclick = () => {
      reset();
      chosen[0].view.focus();
    };
    bar.append(done);
  }

  function toggle(p: Paragraph, range = false) {
    if (locked() || !ordered().includes(p) || ordered().some((row) => row.composing)) return;
    if (range && anchor) {
      const list = ordered();
      const a = list.indexOf(anchor),
        b = list.indexOf(p);
      selected.clear();
      for (const row of list.slice(Math.min(a, b), Math.max(a, b) + 1)) selected.add(row);
    } else if (selected.has(p)) {
      selected.delete(p);
      if (anchor === p) anchor = selected.values().next().value;
    } else {
      selected.add(p);
      anchor = p;
    }
    render();
    handle(p).focus({ preventScroll: true });
  }

  function bind(p: Paragraph, el: HTMLButtonElement, open: () => void) {
    el.onclick = (e) => {
      if (selected.size || e.shiftKey || e.ctrlKey || e.metaKey) toggle(p, e.shiftKey);
      else open();
    };
    el.onkeydown = (e) => {
      if (!selected.size || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
      e.preventDefault();
      const list = ordered();
      const next = list[list.indexOf(p) + (e.key === 'ArrowUp' ? -1 : 1)];
      if (!next) return;
      if (e.shiftKey) toggle(next, true);
      handle(next).focus();
      handle(next).scrollIntoView({ block: 'nearest' });
    };
  }
  return { bind, reset, toggle };
}
