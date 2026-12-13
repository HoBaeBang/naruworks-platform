import { useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { CalendarDays, Check, ChevronRight, ClipboardList, Files, Search, X } from 'lucide-react';
import { get, type Language } from '../api';
import { type Scope, useDriveError } from '../drive/model';
import type { Snapshot } from './editor';
import { contentBlocks } from './content';
import { Paragraph } from './paragraph';
import './templates.css';

export type Template = {
  id: string;
  language: Language;
  title: string;
  description: string;
  blocks: Snapshot['blocks'];
};

const noop = () => {};

// 조회한 블록만 읽기 전용으로 표시한다. 편집기 연결과 변경 요청은 만들지 않는다.
function Preview({
  template,
  close,
  choose,
}: {
  template: Template;
  close: () => void;
  choose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const en = i18n.language === 'en';
  const dialog = useRef<HTMLDialogElement>(null);
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const node = dialog.current!;
    const controller = new AbortController();
    const depths = new Map<string, number>();
    const rows = template.blocks.map((b) => {
      const p = new Paragraph(host.current!, b.blockId, b.text, 0, false, noop, noop);
      p.row.dataset.kind = b.kind;
      p.row.dataset.checked = String(b.checked);
      p.checked = b.checked;
      p.nest(b.parentId, b.parentId ? (depths.get(b.parentId) ?? 0) + 1 : 0);
      depths.set(p.id, p.depth);
      p.applyMarks(b.marks);
      p.view.dom.removeAttribute('role');
      p.view.dom.removeAttribute('aria-label');
      return p;
    });
    contentBlocks(
      () => rows,
      noop,
      () => false,
      noop,
      noop,
      noop,
      noop,
      '',
      controller.signal,
    ).render(false);
    node.showModal();
    return () => {
      node.close();
      controller.abort();
      rows.forEach((p) => p.destroy());
    };
  }, [template]);
  return createPortal(
    <dialog
      ref={dialog}
      className="template-preview"
      aria-labelledby="template-title"
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
    >
      <div className="dialog-heading">
        <h2 id="template-title">
          {template.title} · {en ? 'Preview' : '미리보기'}
        </h2>
        <button type="button" aria-label={t('close')} onClick={close}>
          <X size={20} />
        </button>
      </div>
      <div
        className="doc-body"
        ref={host}
        tabIndex={0}
        role="region"
        aria-label={en ? 'Template content' : '템플릿 본문'}
      />
      <div className="drive-controls">
        <button type="button" className="drive-btn" onClick={close}>
          {t('files.cancel')}
        </button>
        <button type="button" className="drive-btn primary" onClick={choose}>
          {en ? 'Use template' : '이 템플릿 사용'}
        </button>
      </div>
    </dialog>,
    document.body,
  );
}

export function Templates({
  scope,
  selected,
  busy,
  choose,
}: {
  scope: Scope;
  selected?: string;
  busy: boolean;
  choose: (template: Template) => void;
}) {
  const { i18n, t } = useTranslation();
  const en = i18n.language === 'en';
  const [preview, show] = useState<Template>();
  const [query, search] = useState('');
  const catalog = useQuery({
    queryKey: ['docs-templates', scope.sessionId],
    queryFn: ({ signal }) => get<Template[]>('/docs/templates', signal),
    retry: false,
    gcTime: 0,
  });
  useDriveError(catalog.error, scope.expire);
  const term = query.trim().toLowerCase();
  const items = catalog.data?.filter(
    (item) =>
      item.language === i18n.language &&
      (item.title + ' ' + item.description).toLowerCase().includes(term),
  );
  const name = en ? 'Templates' : '템플릿';
  return (
    <section className="doc-templates" aria-label={name}>
      <h2>{name}</h2>
      <label className="template-search">
        <Search aria-hidden size={17} />
        <input
          type="search"
          aria-label={en ? 'Search templates' : '템플릿 검색'}
          value={query}
          onChange={(e) => search(e.target.value)}
          placeholder={en ? 'Search by name or description' : '이름이나 설명으로 검색'}
        />
      </label>
      {catalog.isPending ? (
        <p role="status">{t('loading')}</p>
      ) : catalog.isError ? (
        <div role="alert">
          {en ? 'Could not load templates.' : '템플릿을 불러오지 못했습니다.'}{' '}
          <button type="button" onClick={() => void catalog.refetch()}>
            {t('retry')}
          </button>
        </div>
      ) : !items?.length ? (
        <p role="status">{en ? 'No matching templates.' : '일치하는 템플릿이 없습니다.'}</p>
      ) : (
        items.map((item) => {
          const Icon = item.id.startsWith('weekly-')
            ? CalendarDays
            : item.id.startsWith('meeting-')
              ? ClipboardList
              : Files;
          return (
            <button
              type="button"
              className="template-option"
              key={item.id}
              disabled={busy}
              aria-label={en ? 'Preview ' + item.title : item.title + ' 미리보기'}
              aria-haspopup="dialog"
              aria-pressed={item.id === selected}
              onClick={() => show(item)}
            >
              <Icon aria-hidden size={21} />
              <span>
                <strong>{item.title}</strong>
                {item.description}
              </span>
              {selected === item.id ? (
                <Check aria-hidden size={17} />
              ) : (
                <ChevronRight aria-hidden size={17} />
              )}
            </button>
          );
        })
      )}
      {preview && !catalog.isError && (
        <Preview
          template={preview}
          close={() => show(undefined)}
          choose={() => {
            show(undefined);
            choose(preview);
          }}
        />
      )}
    </section>
  );
}
