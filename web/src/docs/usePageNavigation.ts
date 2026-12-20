import { useEffect, useLayoutEffect, useRef, type MouseEvent } from 'react';
import { useBlocker, useNavigate } from 'react-router-dom';
import type { PageControls } from './editor';

export function usePageNavigation(
  id: string,
  pages: PageControls | undefined,
  renaming: boolean,
  warn: (reason: 'pending') => void,
) {
  const navigate = useNavigate();
  // 같은 탭의 방문 기록 이동에는 beforeunload가 발생하지 않는다.
  const blocker = useBlocker(({ historyAction }) =>
    historyAction === 'POP' && Boolean(
      pages?.unsaved() || renaming || document.querySelector('dialog:modal .doc-property-detail')
    )
  );
  useEffect(() => {
    if (blocker.state === 'blocked') {
      blocker.reset();
      warn('pending');
    }
  }, [blocker, warn]);

  // 편집기의 캡처 단계에서 미저장 이동을 먼저 차단한다. 새 탭과 다른 문서는 기본 링크를 따른다.
  return (event: MouseEvent) => {
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey ||
        event.shiftKey || event.altKey || !(event.target instanceof Element)) return;
    const link = event.target.closest<HTMLAnchorElement>('a[data-page-link]');
    if (!link || link.target || link.hasAttribute('download') || link.origin !== location.origin ||
        link.search || link.hash) return;
    const path = link.pathname.match(/^\/docs\/([^/]+)(?:\/pages\/[0-9a-f-]{36})?$/i);
    if (path?.[1] !== id) return;
    event.preventDefault();
    if (renaming) return warn('pending');
    // 주소를 바꾼 직후 전 페이지의 본문이나 저장됨 표시를 조작할 수 없도록 함께 갱신한다.
    if (link.pathname !== location.pathname) navigate(link.pathname, { flushSync: true });
  };
}

// 도구가 두 줄로 감기는 창에서도 이전 버튼이나 접속자 정보를 남기지 않고 자리만 유지한다.
// 좁은 창에서는 도구 영역이 display: contents라서 기존 한 줄 배치를 그대로 따른다.
export function useToolSpace(loading: boolean) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const tools = ref.current;
    if (loading || !tools) return;
    const measure = () => {
      const box = tools.getBoundingClientRect();
      const drive = tools.querySelector('a')?.getBoundingClientRect();
      const share = tools.querySelector('.doc-share')?.getBoundingClientRect();
      if (!box.width || !drive) return;
      const style = tools.style;
      style.setProperty('--tools-height', box.height + 'px');
      style.setProperty('--drive-top', drive.top - box.top + 'px');
      if (share) {
        style.setProperty('--share-top', share.top - box.top + 'px');
        style.setProperty('--share-left', share.left - box.left + 'px');
      }
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(tools);
    return () => observer.disconnect();
  }, [loading]);
  return ref;
}
