import { useLayoutEffect, useRef, useState } from 'react';

function horizontalInset(node: HTMLElement) {
  const style = getComputedStyle(node);
  if (style.display === 'contents') return 0;
  return parseFloat(style.paddingLeft) + parseFloat(style.paddingRight) +
    parseFloat(style.borderLeftWidth) + parseFloat(style.borderRightWidth);
}

// 페이지가 다시 줄바꿈될 때 보던 문단의 화면 위치만 보정한다.
// 선택과 조합은 편집기 DOM에 그대로 두고, 없어진 문단은 복구하지 않는다.
function keepReadingPosition(body: HTMLElement) {
  let width = body.clientWidth;
  let anchor: { row: Element; top: number; scrollY: number } | undefined;
  const remember = () => {
    if (width !== body.clientWidth || document.querySelector('dialog:modal')) return;
    const box = body.getBoundingClientRect();
    anchor = undefined;
    if (!window.scrollY || box.top > 0 || box.bottom < 0) return;
    const selected = window.getSelection()?.focusNode?.parentElement?.closest('.doc-block');
    const rect = selected?.getBoundingClientRect();
    const row = selected && rect && rect.bottom > 0 && rect.top < window.innerHeight && body.contains(selected)
      ? selected
      : document.elementFromPoint(box.left + box.width / 2, 1)?.closest('.doc-block');
    if (row && body.contains(row)) anchor = { row, top: row.getBoundingClientRect().top, scrollY: window.scrollY };
  };
  const observer = new ResizeObserver(() => {
    if (width !== body.clientWidth) {
      width = body.clientWidth;
      // 새 창에서 스크롤 한도가 줄어든 경우만 자동 이동으로 본다.
      // 크기 변경과 같은 프레임에 직접 이동한 위치는 이전 문단으로 되돌리지 않는다.
      const root = document.documentElement;
      if (anchor && window.scrollY === Math.min(anchor.scrollY, root.scrollHeight - root.clientHeight) &&
          body.contains(anchor.row) && anchor.row.getClientRects().length) {
        window.scrollBy(0, anchor.row.getBoundingClientRect().top - anchor.top);
      }
    }
    remember();
  });
  observer.observe(body);
  window.addEventListener('scroll', remember, { passive: true });
  document.addEventListener('selectionchange', remember);
  return () => {
    observer.disconnect();
    window.removeEventListener('scroll', remember);
    document.removeEventListener('selectionchange', remember);
  };
}

export function useTreeNavigation(active: boolean, pageId?: string) {
  const dock = useRef<HTMLDivElement>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const [host] = useState(() => document.createElement('div'));
  const [wide, setWide] = useState(false);
  const [pinned, pin] = useState(true);
  const [overlay, show] = useState(false);
  useLayoutEffect(() => show(false), [pageId]);
  const open = active && (wide ? pinned : overlay);
  const position = useRef(0);
  const shortcut = useRef<{ button: HTMLButtonElement; search: boolean } | null>(null);
  const lastFocus = useRef<HTMLElement | null>(null);

  useLayoutEffect(() => {
    const rail = dock.current;
    const workspace = rail?.closest<HTMLElement>('.doc-workspace');
    if (!rail || !workspace) return;
    const body = workspace.querySelector<HTMLElement>('.doc-content > .doc-body')!;
    const release = keepReadingPosition(body);
    const measure = () => {
      const insets = Array.from(workspace.querySelectorAll<HTMLElement>(
        '.doc-layout, .doc-paper, .doc-content, .doc-content > .doc-body',
      )).reduce((n, el) => n + horizontalInset(el), 0);
      // 접힌 상태에서도 고정했을 때의 여백과 트리 폭을 똑같이 측정한다.
      const available = workspace.clientWidth - rail.getBoundingClientRect().width - insets;
      const next = window.innerWidth >= 840 && available >= 560;
      setWide(next);
      if (next) show(false);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(workspace);
    window.addEventListener('resize', measure);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', measure);
      release();
    };
  }, [active]);

  useLayoutEffect(() => {
    const button = trigger.current;
    const source = shortcut.current;
    const panel = dialog.current;
    const rail = dock.current;
    if (!panel || !rail || !open) {
      lastFocus.current = null;
      return;
    }
    // 트리와 열린 하위 대화상자를 다시 생성하지 않고 같은 탐색 노드를 옮긴다.
    const parent = wide ? rail : panel;
    parent.append(host);
    const nav = host.querySelector('nav')!;
    if (wide) {
      lastFocus.current?.focus({ preventScroll: true });
    } else {
      panel.toggleAttribute('data-scrollbar', window.innerWidth > document.documentElement.clientWidth);
      panel.showModal();
      panel.querySelector<HTMLButtonElement>('.tree-heading button')?.focus({ preventScroll: true });
    }
    nav.scrollTop = position.current;
    if (!wide && source?.search) {
      const input = nav.querySelector<HTMLInputElement>('input[type=search]');
      input?.focus({ preventScroll: true });
      input?.scrollIntoView({ block: 'center' });
    }
    return () => {
      position.current = nav.scrollTop;
      shortcut.current = null;
      const current = document.activeElement;
      lastFocus.current = panel.open && host.contains(current) && current instanceof HTMLElement ? current : null;
      const focused = panel.open || host.contains(current);
      // 하위 창이 열린 동안 호출 버튼이 숨겨지면 하위 창을 닫은 뒤 탐색 버튼으로 복귀한다.
      const nested = current?.closest('dialog:modal');
      if (nested && nested !== panel) nested.addEventListener('close', () => {
        if (document.activeElement === document.body && !document.querySelector('dialog:modal'))
          button?.focus({ preventScroll: true });
      }, { once: true });
      if (panel.open) panel.close();
      host.remove();
      if (focused && !document.querySelector('dialog:modal'))
        (source?.button.isConnected ? source.button : button)?.focus({ preventScroll: true });
    };
  }, [host, open, wide]);

  return {
    dock, dialog, trigger, host, open, wide,
    fromBar: (button: HTMLButtonElement, search: boolean) => {
      shortcut.current = { button, search };
      show(true);
    },
    toggle: () => wide ? pin(!pinned) : show(!overlay),
    close: () => show(false),
  };
}
