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
type Target = { p: Paragraph; start: number; end: number; text: string };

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
  let target: Target | undefined;
  let panel = '';
  function close() {
    bar.remove();
    bar.replaceChildren();
    target = undefined;
    panel = '';
  }
  function current() {
    const active = document.activeElement;
    if (!active || !editor.contains(active) || locked()) return;
    const p = ordered().find((row) => row.view.dom === active);
    if (!p || p.composing || p.row.hidden || !p.view.editable) return;
    const { from, to, empty } = p.view.state.selection;
    if (!empty) return { p, start: from - 1, end: to - 1, text: p.text };
  }
  function valid(t: Target) {
    return (
      !locked() &&
      t.p.row.isConnected &&
      !t.p.row.hidden &&
      t.p.view.editable &&
      !t.p.composing &&
      t.p.text === t.text
    );
  }
  function place() {
    if (!target) return;
    const { p, start, end } = target;
    if (!valid(target)) {
      close();
      return;
    }
    const first = p.view.coordsAtPos(start + 1),
      last = p.view.coordsAtPos(end + 1);
    const { offsetWidth: w, offsetHeight: h } = bar;
    const x = first.top === last.top ? (first.left + last.right) / 2 : first.left + 65;
    // 짧은 문단은 본문 아래 여백을 활용해 제목이나 앞줄을 가리지 않는다.
    const block = p.view.dom.getBoundingClientRect();
    const below = block.bottom + 10;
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
    return t.p.marks.find((m) => m.kind === kind && m.start <= t.start && m.end >= t.end);
  }
  function apply(t: Target, kind: string, value?: string, remove = false) {
    if (!valid(t)) {
      close();
      return;
    }
    close();
    t.p.view.focus();
    issue(t.p, { action: 'format', kind, value, remove, start: t.start, end: t.end });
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
      if (active(t, kind))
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
      mention(t.p);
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
    if (panel && target?.p === t.p && target.start === t.start && target.end === t.end) return;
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
    { signal },
  );
  window.addEventListener('resize', place, { signal });
  window.addEventListener('scroll', place, { capture: true, signal });
  document.addEventListener(
    'keydown',
    (e) => {
      if (e.isComposing || e.keyCode === 229) return;
      if (e.key === 'Escape' && target) {
        const p = target.p;
        close();
        p.view.focus();
        e.preventDefault();
        return;
      }
      if (!editor.contains(e.target as Node)) return;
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
  signal.addEventListener('abort', close, { once: true });
  return { close, refresh };
}
