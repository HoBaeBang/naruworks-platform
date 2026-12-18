import { useEffect, useState, useSyncExternalStore, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Icon } from './Details';
import { DocumentTree, Toggle } from './DocumentTree';
import type { DriveScope, Item, Scope } from './model';

type Position = { left: number; top: number };

export function FileRow({
  item,
  active,
  onClick,
  scope,
  canOpen = true,
  name,
  summary,
  children,
}: {
  item: Item;
  active: boolean;
  onClick: () => void;
  scope: DriveScope;
  canOpen?: boolean;
  name: ReactNode;
  summary: string;
  children: ReactNode;
}) {
  const [expanded, expand] = useState(false);
  const doc = scope.docsVisible && canOpen && item.documentId;
  const [point, setPoint] = useState<Position | null>(null);
  const [visible, show] = useState(false);
  useEffect(() => {
    if (!point) return;
    const timer = setTimeout(() => show(true), 240);
    const close = () => setPoint(null);
    const events = ['scroll', 'resize', 'blur', 'keydown', 'pointerdown', 'visibilitychange'];
    events.forEach((event) => window.addEventListener(event, close, true));
    return () => {
      clearTimeout(timer);
      show(false);
      events.forEach((event) => window.removeEventListener(event, close, true));
    };
  }, [point]);

  return (
    <>
      <tr
        data-active={active}
        onClick={onClick}
        onPointerEnter={(event) => {
          if (
            item.kind !== 'file' ||
            event.pointerType !== 'mouse' ||
            event.buttons ||
            !matchMedia('(hover: hover) and (pointer: fine)').matches
          )
            return;
          const { top, bottom } = event.currentTarget.getBoundingClientRect();
          setPoint({
            left: Math.max(8, Math.min(innerWidth - 240, event.clientX + 14)),
            top: Math.max(8, bottom + 204 < innerHeight ? bottom + 6 : top - 202),
          });
        }}
        onPointerLeave={() => setPoint(null)}
        onPointerCancel={() => setPoint(null)}
      >
        <td>
          {doc ? (
            <div className="drive-doc-name">
              <Toggle title={item.name} expanded={expanded} toggle={() => expand(!expanded)} />
              {name}
            </div>
          ) : (
            name
          )}
          <small>{summary}</small>
        </td>
        {children}
        {visible &&
          point &&
          createPortal(
            <Thumbnail key={item.updatedAt} item={item} position={point} expire={scope.expire} />,
            document.body,
          )}
      </tr>
      {doc && expanded && (
        <ExpandedRow>
          <DocumentTree key={doc} documentId={doc} item={item} scope={scope} />
        </ExpandedRow>
      )}
    </>
  );
}

// 모바일에서는 숨긴 네 열을 제외해야 첫 행의 파일명이 눌리지 않는다.
const compact = matchMedia('(max-width: 767px)');
function onResize(update: () => void) {
  compact.addEventListener('change', update);
  return () => compact.removeEventListener('change', update);
}
function ExpandedRow({ children }: { children: ReactNode }) {
  const mobile = useSyncExternalStore(onResize, () => compact.matches);
  return (
    <tr className="drive-outline">
      <td colSpan={mobile ? 2 : 6}>{children}</td>
    </tr>
  );
}

function Thumbnail({
  item,
  position,
  expire,
}: {
  item: Item;
  position: Position;
  expire: Scope['expire'];
}) {
  const { t } = useTranslation();
  const [url, setUrl] = useState<string | null>('');
  const { id, thumbnailStatus, isLitpageDoc, documentId } = item;
  const skip =
    documentId || isLitpageDoc || thumbnailStatus === 'unsupported' || thumbnailStatus === 'failed';
  useEffect(() => {
    if (skip) return;
    const abort = new AbortController();
    let current = '';
    let timer: number;
    let retries = 0;
    const clear = () => {
      if (current) URL.revokeObjectURL(current);
      current = '';
    };
    async function load() {
      const deadline = window.setTimeout(() => abort.abort(), 3000);
      try {
        const response = await fetch(
          '/api/v1/drive/files/' + encodeURIComponent(id) + '/thumbnail',
          {
            cache: 'no-store',
            signal: abort.signal,
            redirect: 'error',
          },
        );
        if (abort.signal.aborted) return;
        if (response.status === 401) expire();
        if (response.status === 204 && retries < 3) {
          timer = window.setTimeout(load, 1000 * 2 ** retries++);
        }
        if (response.status !== 200 || response.headers.get('Content-Type') !== 'image/webp') {
          clear();
          setUrl([401, 403, 404].includes(response.status) ? null : '');
          return;
        }
        const blob = await response.blob();
        if (abort.signal.aborted) return;
        clear();
        current = URL.createObjectURL(blob);
        setUrl(current);
        // 포인터를 오래 두어도 공유 회수 후 기존 이미지를 계속 표시하지 않는다.
        timer = window.setTimeout(load, 4000);
      } catch {
        clear();
        setUrl('');
      } finally {
        clearTimeout(deadline);
      }
    }
    timer = window.setTimeout(load, 0);
    return () => {
      abort.abort();
      clearTimeout(timer);
      clear();
    };
  }, [id, skip, expire]);

  if (url === null) return null;
  return (
    <figure className="drive-thumbnail" style={position}>
      {url && !skip ? (
        <img alt={t('files.thumbnail', { name: item.name })} src={url} onError={() => setUrl('')} />
      ) : (
        <Icon item={item} width={48} />
      )}
      <figcaption>{item.name}</figcaption>
    </figure>
  );
}
