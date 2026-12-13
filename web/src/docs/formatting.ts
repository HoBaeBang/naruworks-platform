import { bindRanges, paint, type Span } from './ranges';
import { linkAddress, type Paragraph } from './paragraph';
import { button, label } from './selection';
import type { Operation } from './commands';

const actions = [
  ['bold', 'B', '굵게', 'Bold'],
  ['italic', 'I', '기울임', 'Italic'],
  ['underline', 'U', '밑줄', 'Underline'],
  ['strike', 'S', '취소선', 'Strikethrough'],
  ['code', '‹›', '인라인 코드', 'Inline code'],
  ['color', 'A', '글자색', 'Text color'],
  ['highlight', 'A', '배경색', 'Highlight'],
  ['link', '', '링크', 'Link'],
  ['mention', '@', '날짜·페이지 멘션', 'Date or page mention'],
];
const palette = [
  ['blue', '파랑'],
  ['red', '빨강'],
  ['green', '초록'],
  ['amber', '노랑'],
];
type Target = Span[];

export function bindFormatting(
  editor: HTMLElement,
  ordered: () => Paragraph[],
  issue: (p: Paragraph, op: Operation) => void,
  locked: () => boolean,
  signal: AbortSignal,
  mention: (p: Paragraph) => void,
) {
  const bar = document.createElement('div');
  bar.className = 'inline-tools';
  bar.setAttribute('role', 'group');
  bar.setAttribute('aria-label', label('선택 서식', 'Selection formatting'));
  bar.tabIndex = -1;
  let target: Target | undefined;
  let panel = '';
  function close() {
    if (target) paint([]);
    bar.remove();
    bar.replaceChildren();
    target = undefined;
    panel = '';
  }
  function current() {
    const active = document.activeElement;
    if (target && bar.contains(active) && valid(target)) return target;
    if (!active || !editor.contains(active) || locked()) return;
    const p = ordered().find((row) => row.view.dom === active);
    if (!p || p.leaf || p.composing || p.row.hidden || !p.view.editable) return;
    const { from, to, empty } = p.view.state.selection;
    if (!empty) return [{ p, start: from - 1, end: to - 1, text: p.text }];
  }
  function valid(t: Target) {
    return (
      !locked() &&
      t.length > 0 &&
      t.every(
        (t) =>
          !t.p.leaf &&
          !!t.p.id &&
          t.p.row.isConnected &&
          !t.p.row.hidden &&
          t.p.view.editable &&
          !t.p.composing &&
          t.p.text === t.text,
      )
    );
  }
  function place() {
    if (!target) return;
    const { p, start } = target[0];
    const tail = target[target.length - 1];
    if (!valid(target)) {
      close();
      return;
    }
    const first = p.view.coordsAtPos(start + 1),
      last = tail.p.view.coordsAtPos(tail.end + 1);
    const { offsetWidth: w, offsetHeight: h } = bar;
    const x = first.top === last.top ? (first.left + last.right) / 2 : first.left + 65;
    // 짧은 문단은 본문 아래 여백을 활용해 제목이나 앞줄을 가리지 않는다.
    const block = p.view.dom.getBoundingClientRect();
    const below = tail.p.view.dom.getBoundingClientRect().bottom + 10;
    const y =
      block.height < 165 && below + h < innerHeight - 10
        ? below
        : first.top > h + 16
          ? first.top - h - 9
          : last.bottom + 9;
    bar.style.left = Math.max(8, Math.min(innerWidth - w - 8, x - w / 2)) + 'px';
    bar.style.top = Math.max(8, Math.min(innerHeight - h - 8, y)) + 'px';
  }
  function active(t: Target, kind: string) {
    const marks = t.map(({ p, start, end }) =>
      p.marks.find((m) => m.kind === kind && m.start <= start && m.end >= end),
    );
    return marks.every((m) => m && m.value === marks[0]?.value) ? marks[0] : undefined;
  }
  function apply(t: Target, kind: string, value?: string, remove = false) {
    if (!valid(t)) {
      close();
      return;
    }
    close();
    const { p, start, end } = t[0];
    if (t.length === 1) {
      p.view.focus();
      issue(p, { action: 'format', kind, value, remove, start, end });
    } else {
      p.focus(start);
      const ranges = t.map(({ p, start, end }) => ({ blockId: p.id, start, end }));
      issue(p, { action: 'formatRanges', ranges, kind, value, remove });
    }
  }
  function add(text: string, name: string, run: () => void) {
    const el = button(text, name);
    el.onmousedown = (e) => e.preventDefault();
    el.onclick = run;
    bar.append(el);
    return el;
  }
  function show(t: Target, kind = '') {
    target = t;
    panel = kind;
    bar.replaceChildren();
    bar.dataset.panel = kind;
    if (!bar.isConnected) document.body.append(bar);
    if (t.length > 1 && !kind) {
      const count = document.createElement('strong');
      count.textContent = label(`${t.length}문단`, `${t.length} blocks`);
      bar.append(count);
    }
    if (kind === 'link') {
      const input = document.createElement('input');
      input.type = 'url';
      input.placeholder = 'https://';
      input.autocomplete = 'off';
      input.setAttribute('aria-label', label('링크 주소', 'Link address'));
      input.value = active(t, kind)?.value ?? '';
      bar.append(input);
      const address = linkAddress(input.value);
      if (address)
        add('↗', label('링크 열기', 'Open link'), () =>
          window.open(address, '_blank', 'noopener,noreferrer'),
        );
      function submit() {
        const value = linkAddress(input.value.trim());
        if (!value) {
          input.setCustomValidity(
            label('http 또는 https 주소를 입력하세요.', 'Enter an HTTP or HTTPS URL.'),
          );
          input.reportValidity();
          return;
        }
        apply(t, kind, value);
      }
      input.oninput = () => input.setCustomValidity('');
      input.onkeydown = (e) => {
        if (e.key === 'Enter' && !e.isComposing) {
          e.preventDefault();
          submit();
        }
      };
      add(label('적용', 'Apply'), label('링크 적용', 'Apply link'), submit);
      if (
        t.some(({ p, start, end }) =>
          p.marks.some((m) => m.kind === 'link' && m.start < end && m.end > start),
        )
      )
        add(label('해제', 'Remove'), label('링크 해제', 'Remove link'), () =>
          apply(t, kind, undefined, true),
        );
      input.focus({ preventScroll: true });
      input.select();
    } else if (kind) {
      for (const [value, ko] of palette) {
        const el = add('A', label(ko, value), () => apply(t, kind, value));
        el.dataset[kind] = value;
        el.setAttribute('aria-pressed', String(active(t, kind)?.value === value));
      }
      add(label('기본', 'Reset'), label('색상 해제', 'Reset color'), () =>
        apply(t, kind, undefined, true),
      );
    } else {
      for (const [key, icon, ko, en] of actions) {
        if (key === 'mention' && t.length > 1) continue;
        const el = add(icon, label(ko, en), () => run(t, key));
        el.dataset.kind = key;
        el.setAttribute('aria-pressed', String(Boolean(active(t, key))));
      }
    }
    place();
  }
  function run(t: Target, kind: string) {
    if (!valid(t)) {
      close();
      return;
    }
    if (kind === 'mention') {
      close();
      mention(t[0].p);
      return;
    }
    if (['link', 'color', 'highlight'].includes(kind)) {
      const keyboard = bar.contains(document.activeElement);
      show(t, kind);
      if (keyboard && kind !== 'link') bar.querySelector('button')?.focus();
    } else apply(t, kind, undefined, Boolean(active(t, kind)));
  }
  // ProseMirror가 선택 범위를 갱신한 뒤에만 도구를 표시한다.
  function refresh() {
    if (target && !valid(target)) close();
    if (bar.contains(document.activeElement)) return;
    const t = current();
    if (!t) {
      close();
      return;
    }
    if (
      panel &&
      target?.length === 1 &&
      target[0].p === t[0].p &&
      target[0].start === t[0].start &&
      target[0].end === t[0].end
    )
      return;
    show(t);
  }
  document.addEventListener(
    'focusin',
    (e) => {
      if (!bar.contains(e.target as Node) && !editor.contains(e.target as Node)) close();
    },
    { signal },
  );
  document.addEventListener(
    'pointerdown',
    (e) => {
      if (!bar.contains(e.target as Node)) close();
    },
    { capture: true, signal },
  );
  window.addEventListener('resize', place, { signal });
  window.addEventListener('scroll', place, { capture: true, signal });
  document.addEventListener(
    'keydown',
    (e) => {
      if (e.isComposing || e.keyCode === 229) return;
      if (e.key === 'Escape' && target) {
        const { p, start } = target[0];
        const multi = target.length > 1;
        close();
        if (multi) p.focus(start);
        else p.view.focus();
        e.preventDefault();
        return;
      }
      if (
        !editor.contains(e.target as Node) &&
        !(bar.contains(e.target as Node) && !(e.target instanceof HTMLInputElement))
      )
        return;
      const t = current();
      if (!t) return;
      if (e.altKey && e.key === 'F10') {
        e.preventDefault();
        show(t);
        bar.querySelector('button')?.focus();
        return;
      }
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return;
      const key = (
        { KeyB: 'bold', KeyI: 'italic', KeyU: 'underline', KeyK: 'link' } as Record<string, string>
      )[e.code];
      if (key) {
        e.preventDefault();
        e.stopPropagation();
        run(t, key);
      }
    },
    { capture: true, signal },
  );
  editor.addEventListener(
    'click',
    (e) => {
      const link =
        e.target instanceof Element
          ? e.target.closest<HTMLAnchorElement>('.ProseMirror a[href]')
          : null;
      if (!link || !link.closest('[contenteditable="true"]')) return;
      e.preventDefault();
      if (link.dataset.page || e.ctrlKey || e.metaKey)
        window.open(link.href, '_blank', 'noopener,noreferrer');
    },
    { signal },
  );
  function select(t: Target) {
    if (!valid(t)) return;
    close();
    if (t.length === 1) {
      const { p, start, end } = t[0];
      p.select(start, end);
      refresh();
      return;
    }
    window.getSelection()?.removeAllRanges();
    show(t);
    bar.focus({ preventScroll: true });
    paint(t);
  }
  const resetDrag = bindRanges(editor, ordered, locked, select, signal);
  document.addEventListener(
    'copy',
    (e) => {
      if (
        !target ||
        target.length < 2 ||
        !bar.contains(document.activeElement) ||
        document.activeElement instanceof HTMLInputElement ||
        !e.clipboardData ||
        !valid(target)
      )
        return;
      e.preventDefault();
      e.clipboardData.setData(
        'text/plain',
        target.map((s) => s.text.slice(s.start, s.end)).join('\n'),
      );
    },
    { signal },
  );
  signal.addEventListener('abort', close, { once: true });
  return {
    close,
    refresh,
    resetDrag,
    blocks: (rows: Paragraph[]) =>
      select(rows.map((p) => ({ p, text: p.text, start: 0, end: p.text.length }))),
  };
}
