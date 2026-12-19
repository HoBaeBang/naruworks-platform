import { useLayoutEffect } from 'react';

const detail = 'dialog:has(> .doc-threads, > .share-pane, > .doc-property-detail)';

// 기본 초점 복귀는 Modal에 맡긴다. 접으면서 호출 버튼이 숨은 경우에만
// 같은 도구를 다시 펼칠 수 있는 버튼을 찾는다.
function returnToTools(trigger: HTMLButtonElement) {
  if (!trigger.isConnected || trigger.disabled || trigger.getClientRects().length ||
      document.activeElement !== document.body || document.querySelector('dialog[open]')) return;
  const tools = trigger.closest('.doc-extra')
    ? trigger.closest('.doc-layout')?.querySelector<HTMLButtonElement>('.doc-more')
    : trigger.closest('.db-panel')?.querySelector<HTMLButtonElement>(
      trigger.closest('.db-actions') ? '.db-more' : '.db-summary-toggle',
    );
  tools?.focus();
}

export function useDetailPanel(location: string, columnSeq?: number, rowSeq?: number) {
  useLayoutEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    const triggers = new WeakMap<HTMLDialogElement, HTMLButtonElement>();
    // 포털에 열린 창도 showModal이 배경을 비활성화하기 전에 호출 대상을 확인한다.
    function toggle(event: Event) {
      const dialog = event.target;
      if (!(dialog instanceof HTMLDialogElement) || !dialog.matches(detail)) return;
      if (!dialog.open) {
        const button = document.activeElement;
        if (button instanceof HTMLButtonElement && button.closest('.doc-workspace'))
          triggers.set(dialog, button);
        return;
      }
      // close 이벤트는 같은 창을 다시 연 뒤 도착할 수 있으므로 이번 닫기만 처리한다.
      const trigger = triggers.get(dialog);
      triggers.delete(dialog);
      if (trigger) queueMicrotask(() => {
        if (!signal.aborted && !dialog.open) returnToTools(trigger);
      });
    }
    document.addEventListener('beforetoggle', toggle, { capture: true, signal });
    // 접근 범위가 바뀌면 사라진 항목으로 돌아갈 예약도 함께 버린다.
    return () => controller.abort();
  }, [location, columnSeq, rowSeq]);

  useLayoutEffect(() => {
    const viewport = window.visualViewport;
    if (!viewport) return;
    function fit(event: Event) {
      const dialog = document.querySelector<HTMLDialogElement>(detail + '[open]');
      if (!dialog || !viewport) return;
      // 확대 중에는 브라우저가 직접 화면을 이동하도록 둔다.
      const bottom = viewport.scale === 1 ? Math.max(0, innerHeight - viewport.height - viewport.offsetTop) : 0;
      dialog.style.setProperty('--detail-bottom', bottom + 'px');
      dialog.style.setProperty('--detail-height', viewport.scale === 1 ? viewport.height + 'px' : '100dvh');
      if (viewport.scale === 1 && event.type === 'resize') {
        const field = dialog.querySelector<HTMLElement>('input:focus, textarea:focus, select:focus');
        field?.scrollIntoView({ block: 'nearest' });
      }
    }
    viewport.addEventListener('resize', fit);
    viewport.addEventListener('scroll', fit);
    document.addEventListener('toggle', fit, true);
    return () => {
      viewport.removeEventListener('resize', fit);
      viewport.removeEventListener('scroll', fit);
      document.removeEventListener('toggle', fit, true);
    };
  }, []);
}
