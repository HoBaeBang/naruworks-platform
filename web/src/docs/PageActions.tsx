import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Archive, LockKeyhole, MoreHorizontal, Trash2, UnlockKeyhole } from 'lucide-react';
import { Modal } from '../Common';
import type { PageState } from './commands';
import type { Page, PageControls } from './editor';

type Choice = { page: Page; next: PageState; label: string };
type Props = {
  view: PageControls;
  current: Page;
  root: boolean;
  inherited: boolean;
  ready: boolean;
  clearWarning: () => void;
};

export function PageActions({ view, current, root, inherited, ready, clearWarning }: Props) {
  const { i18n, t } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [seq, open] = useState<number>();
  const [choice, choose] = useState<Choice>();
  const [failed, fail] = useState(false);
  const locked = view.pageState === 'locked';
  const title = root
    ? label('보관함과 휴지통', 'Archive and trash')
    : label('페이지 관리', 'Manage page');
  const unlock = label('잠금 해제', 'Unlock page');
  const close = () => {
    open(undefined);
    choose(undefined);
    fail(false);
  };
  const confirm = () => {
    if (
      !choice ||
      seq !== view.headSeq ||
      !view.run({
        action: 'setPageState',
        id: choice.page.id,
        state: choice.next,
      })
    ) {
      fail(true);
      return;
    }
    close();
  };
  const restoreList = (state: 'archived' | 'trashed') => {
    const rows = view.inactivePages.filter((p) => p.state === state);
    const archive = state === 'archived';
    const action = archive ? label('보관 해제', 'Unarchive') : label('복원', 'Restore');
    return (
      <section>
        <h3>{archive ? label('보관함', 'Archive') : label('휴지통', 'Trash')}</h3>
        {!rows.length && <p>{label('비어 있습니다.', 'Empty')}</p>}
        {rows.map((page) => (
          <div key={page.id} className="restore-page">
            <span>{page.title}</span>
            <button
              className="drive-btn"
              aria-label={page.title + ' ' + action}
              onClick={() => choose({ page, next: 'active', label: action })}
            >
              {action}
            </button>
          </div>
        ))}
      </section>
    );
  };
  const description =
    choice?.next === 'locked'
      ? label(
          '이 페이지와 모든 하위 페이지를 읽기 전용으로 전환합니다.',
          'This page and all its subpages will be read-only.',
        )
      : choice?.next === 'archived' || choice?.next === 'trashed'
        ? label(
            '하위 페이지도 함께 이동합니다. 문서 첫 페이지의 보관함과 휴지통에서 되돌릴 수 있습니다.',
            'Subpages will move too. Restore them from Archive and trash on the document home page.',
          )
        : label(
            '하위 페이지는 각각의 이전 상태를 유지합니다.',
            'Subpages keep their previous states.',
          );
  return (
    <>
      {locked && (
        <span className="page-lock" role="status">
          <LockKeyhole size={14} aria-hidden />
          {inherited
            ? label('상위 페이지 잠금', 'Parent locked')
            : label('잠긴 페이지', 'Page locked')}
        </span>
      )}
      {view.canManagePages && !current.protectedBranch && !inherited && (
        <button
          aria-label={locked ? unlock : title}
          title={locked ? unlock : title}
          disabled={!ready}
          onClick={() => {
            clearWarning();
            open(view.headSeq);
            if (locked) choose({ page: current, next: 'active', label: unlock });
          }}
        >
          {root ? (
            <>
              <Archive size={15} aria-hidden />
              {title}
            </>
          ) : locked ? (
            <UnlockKeyhole size={16} aria-hidden />
          ) : (
            <MoreHorizontal size={18} aria-hidden />
          )}
        </button>
      )}
      {seq !== undefined &&
        createPortal(
          <Modal title={choice?.label ?? title} close={close}>
            <div className="page-actions">
              {seq !== view.headSeq || failed ? (
                <p role="alert">
                  {label(
                    '문서가 변경되었거나 저장 중입니다. 닫고 다시 시도해 주세요.',
                    'The document changed or is saving. Close and try again.',
                  )}
                </p>
              ) : choice ? (
                <>
                  <strong>{choice.page.title}</strong>
                  <p>{description}</p>
                  <div className="drive-controls">
                    <button type="button" className="drive-btn" onClick={close}>
                      {t('files.cancel')}
                    </button>
                    <button
                      type="button"
                      className="drive-btn primary"
                      disabled={!ready}
                      onClick={confirm}
                    >
                      {choice.label}
                    </button>
                  </div>
                </>
              ) : root ? (
                <>
                  {restoreList('archived')}
                  {restoreList('trashed')}
                </>
              ) : (
                <>
                  <strong>{current.title}</strong>
                  {(
                    [
                      ['locked', label('페이지 잠금', 'Lock page'), LockKeyhole],
                      ['archived', label('페이지 보관', 'Archive page'), Archive],
                      ['trashed', label('휴지통으로 이동', 'Move to trash'), Trash2],
                    ] as const
                  ).map(([next, text, Icon]) => (
                    <button
                      key={next}
                      className="drive-btn"
                      onClick={() => choose({ page: current, next, label: text })}
                    >
                      <Icon size={16} aria-hidden />
                      {text}
                    </button>
                  ))}
                </>
              )}
            </div>
          </Modal>,
          document.body,
        )}
    </>
  );
}
