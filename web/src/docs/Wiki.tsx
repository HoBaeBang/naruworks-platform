import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { BadgeCheck, BookOpen, Clock3, FileText, UserRound } from 'lucide-react';
import { Modal } from '../Common';
import type { Page, PageControls, WikiAssignment } from './editor';
import type { PageOperation } from './commands';
import { PageAppearance } from './PageStyle';
import './wiki.css';

type Props = {
  view: PageControls;
  documentId: string;
  title: string;
  current?: Page;
  ready: boolean;
};
type Task = 'switch' | 'assign' | 'verify' | 'cancel';

function Status({ entry, ready }: { entry?: WikiAssignment; ready: boolean }) {
  const { i18n } = useTranslation();
  const en = i18n.language === 'en';
  const [elapsed, setElapsed] = useState<WikiAssignment>();
  // 재조회 응답이 지연되어도 만료 경계를 넘긴 검증을 유효하다고 표시하지 않는다.
  useEffect(() => {
    if (entry?.remainingMs && entry.remainingMs <= 2_147_483_647) {
      const timer = window.setTimeout(() => setElapsed(entry), entry.remainingMs);
      return () => window.clearTimeout(timer);
    }
  }, [entry]);
  if (!entry?.expiresOn) return <span>{en ? 'Unverified' : '미검증'}</span>;
  if (!ready || elapsed === entry) return <span>{en ? 'Checking' : '확인 중'}</span>;
  const valid = Boolean(entry.remainingMs);
  const Icon = valid ? BadgeCheck : Clock3;
  return (
    <span className={valid ? 'wiki-valid' : 'wiki-expired'}>
      <Icon size={16} aria-hidden />
      {valid ? (en ? 'Verified through' : '검증 완료 · 만료일') : (en ? 'Expired' : '만료됨')}
      <time dateTime={entry.expiresOn}>{entry.expiresOn} KST</time>
    </span>
  );
}

export function Wiki(props: Props) {
  return (
    <>
      <PageAppearance
        key={props.view.canEdit ? 'edit' : 'read'}
        view={props.view}
        ready={props.ready}
      />
      <WikiPanel {...props} />
    </>
  );
}

function WikiPanel({ view, documentId, title, current, ready }: Props) {
  const { t, i18n } = useTranslation();
  const label = (ko: string, en: string) => i18n.language === 'en' ? en : ko;
  const [mine, filter] = useState(false);
  const [task, open] = useState<{ kind: Task; seq: number }>();
  const [choice, select] = useState('');
  const [date, enter] = useState('');
  const [failed, fail] = useState(false);
  const [saving, save] = useState(false);
  const { wiki } = view;
  if (!wiki && (!view.isOwner || current)) return null;
  const home = '/docs/' + documentId;
  const root = { id: documentId, title };
  const entries = new Map(wiki?.assignments.map(item => [item.id, item]));
  const entry = entries.get(current?.id ?? documentId);
  const pages = current ? [current] : [root, ...view.pages.filter(p => !p.sourceId)];
  const shown = mine && !current ? pages.filter(p => entries.get(p.id)?.mine) : pages;
  const actions = {
    switch: wiki ? label('위키 해제', 'Turn off wiki') : label('위키로 전환', 'Turn into wiki'),
    assign: label('담당자 지정', 'Assign editor'),
    verify: label('페이지 검증', 'Verify page'),
    cancel: label('검증 취소', 'Remove verification'),
  };
  function begin(kind: Task) {
    select('');
    enter('');
    fail(false);
    open({ kind, seq: view.headSeq });
  }
  const close = () => open(undefined);
  function submit(kind: Task) {
    if (saving || !ready) return;
    const operations: Record<Task, PageOperation> = {
      switch: { action: 'setWiki', enabled: !wiki },
      assign: { action: 'assignWiki', choice: choice === 'remove' ? null : choice },
      verify: { action: 'verifyWiki', expiresOn: date },
      cancel: { action: 'cancelWikiVerification' },
    };
    fail(false);
    if (!view.run(operations[kind], error => {
      save(false);
      if (error) fail(true);
      else {
        if (kind === 'switch') filter(false);
        close();
      }
    })) fail(true);
    else save(true);
  }
  const action = (kind: Task) => (
    <button className="wiki-action" disabled={!ready || saving} onClick={() => begin(kind)}>
      {actions[kind]}
    </button>
  );
  const stale = task && task.seq !== view.headSeq;
  const heading = label('위키 홈', 'Wiki home');
  return (
    <>
      {!wiki ? (
        <div className="wiki-switch"><BookOpen size={16} aria-hidden />{action('switch')}</div>
      ) : (
        <section className="wiki" aria-label={current ? label('위키 페이지', 'Wiki page') : heading}>
          <div className="wiki-header">
            <h2><BookOpen size={18} aria-hidden />{current ? <a data-page-link="" href={home}>{heading}</a> : heading}</h2>
            {!current && view.isOwner && action('switch')}
          </div>
          {!current && (
            <div className="wiki-filter">
              <button aria-pressed={!mine} onClick={() => filter(false)}>{label('전체 페이지', 'All pages')} {pages.length}</button>
              <button aria-pressed={mine} onClick={() => filter(true)}>{label('내 담당 페이지', 'Assigned to me')} {wiki.assignments.filter(a => a.mine).length}</button>
            </div>
          )}
          {!shown.length && <p>{label('내가 담당하는 페이지가 없습니다.', 'No pages assigned to you.')}</p>}
          <ul>
            {shown.map(page => {
              const active = page.id === (current?.id ?? documentId);
              const item = entries.get(page.id);
              return (
                <li key={page.id}>
                  {!current && (active ? <strong>{label('첫 페이지', 'Start page')}</strong> :
                    <a data-page-link="" href={home + '/pages/' + page.id}><FileText size={15} aria-hidden />{page.title}</a>)}
                  <div className="wiki-status">
                    <span><UserRound size={14} aria-hidden />{item?.assignee ?? label('담당자 없음', 'Unassigned')}</span>
                    <Status entry={item} ready={ready} />
                  </div>
                  {active && view.canEdit && (view.isOwner || item?.mine) && (
                    <div className="wiki-actions">
                      {view.isOwner && action('assign')}
                      {item?.mine && action('verify')}
                      {item?.mine && item.expiresOn && action('cancel')}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {task && createPortal(
        <Modal title={actions[task.kind]} close={close}>
          <form className="page-form" onSubmit={event => { event.preventDefault(); if (!stale) submit(task.kind); }}>
            <strong>{current?.title ?? title}</strong>
            {task.kind === 'switch' && (
              <p>{wiki
                ? label('본문과 하위 페이지, 공유 권한은 유지됩니다. 담당자와 검증 기록은 삭제되며 다시 전환해도 복구되지 않습니다.',
                  'Content, subpages and sharing stay the same. Assignments and verifications are deleted permanently.')
                : label('첫 페이지와 일반 하위 페이지를 위키로 관리합니다. 본문과 공유 권한은 그대로 유지됩니다.',
                  'Manage the start page and regular subpages as a wiki. Content and sharing stay the same.')}</p>
            )}
            {task.kind === 'assign' && (
              <>
                <label>
                  {label('페이지 담당자', 'Page editor')}
                  <select value={choice} onChange={e => select(e.target.value)} required>
                    <option value="" disabled>{label('편집자 선택', 'Choose an editor')}</option>
                    {entry && <option value="remove">{label('지정 해제', 'Unassign')}</option>}
                    {wiki?.choices.map(c => <option key={c.choice} value={c.choice} disabled={c.label === entry?.assignee}>{c.label}</option>)}
                  </select>
                </label>
                <p>{label('이미 편집할 수 있는 회원만 지정합니다. 담당자를 바꾸거나 해제하면 검증이 취소됩니다.',
                  'Only existing editors are eligible. Changing or removing the editor clears verification.')}</p>
              </>
            )}
            {task.kind === 'verify' && (
              <>
                <label>{label('만료일 (KST)', 'Expiry date (KST)')}
                  <input type="date" required value={date} onChange={e => enter(e.target.value)} />
                </label>
                <p>{label('한국 시간으로 선택한 날짜가 끝날 때까지 유효합니다. 본문을 수정하면 다시 검증해야 합니다.',
                  'Valid through the selected date in Korea. Editing the content clears verification.')}</p>
              </>
            )}
            {task.kind === 'cancel' && <p>{label('이 페이지를 미검증 상태로 되돌립니다.', 'This page will be marked unverified.')}</p>}
            {(failed || stale) && <p role="alert">{label('문서가 변경되었거나 저장할 수 없습니다. 최신 담당자와 만료일을 확인해 주세요.',
              'Could not save. Check the latest assignment and expiry date.')}</p>}
            <div className="drive-controls">
              <button type="button" className="drive-btn" onClick={close}>{t('files.cancel')}</button>
              <button className="drive-btn primary" disabled={!ready || stale || saving}>{actions[task.kind]}</button>
            </div>
          </form>
        </Modal>, document.body,
      )}
    </>
  );
}
