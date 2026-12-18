import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AtSign, Users, X } from 'lucide-react';
import { ApiError, change } from '../api';
import type { AssigneeChoice } from './editor';

export type MentionTarget = {
  editors: boolean;
  sessionId: string;
  documentId: string;
  pageId?: string;
  threadId?: string;
  propertyId?: string;
};

export function CommentMention({
  target,
  disabled,
  selected,
  choose,
}: {
  target: MentionTarget;
  disabled: boolean;
  selected: AssigneeChoice | null;
  choose: (member?: AssigneeChoice) => void;
}) {
  const { i18n } = useTranslation();
  const l = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const [name, type] = useState('');
  const [items, list] = useState<AssigneeChoice[]>();
  const [failed, fail] = useState(false);
  const [empty, noEditors] = useState(false);
  const group = selected?.choice.startsWith('editors:');
  const title = l('공유 편집자', 'Shared editors');
  const scope = l(
    '이 댓글을 읽을 수 있는 현재 공유 편집자 모두에게 알립니다. 보기 회원은 제외합니다.',
    'Notify all current shared editors who can read this comment. Viewers are excluded.',
  );
  const [busy, pending] = useState(false);
  const request = useRef<AbortController | null>(null);
  useEffect(() => () => request.current?.abort(), []);
  const valid = name.trim().length > 0 && !/[@＠]/.test(name);
  async function search(editors = false) {
    if ((editors ? !target.editors : !valid) || disabled || busy) return;
    noEditors(false);
    const controller = new AbortController();
    request.current = controller;
    pending(true);
    fail(false);
    list(undefined);
    try {
      const { documentId, pageId, sessionId, threadId, propertyId } = target;
      const path =
        '/docs/documents/' +
        documentId +
        (editors ? '/threads/editor-mention' : '/threads/mention-choices') +
        (pageId ? '?pageId=' + pageId : '');
      const response = await change(sessionId, path, {
        method: 'POST',
        signal: AbortSignal.any([controller.signal, AbortSignal.timeout(7000)]),
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name: editors ? undefined : name.trim(), propertyId, threadId }),
      });
      const data = await response.json();
      if (data.sessionId !== sessionId) throw new Error('SESSION_CHANGED');
      if (!controller.signal.aborted) {
        if (editors) choose({ label: title, choice: data.choice });
        else list(data.items);
      }
    } catch (error) {
      if (!controller.signal.aborted) {
        if (error instanceof ApiError && error.code === 'NO_SHARED_EDITORS') noEditors(true);
        else fail(true);
      }
    } finally {
      if (!controller.signal.aborted) pending(false);
    }
  }

  return (
    <fieldset disabled={disabled} className="thread-mention">
      <legend>
        {target.editors
          ? l('멘션 대상', 'Mention recipient')
          : l('회원 한 명 멘션', 'Mention one person')}
      </legend>
      {selected ? (
        <div>
          <strong>
            {group ? <Users size={16} aria-hidden /> : <AtSign size={15} aria-hidden />}{' '}
            {group ? title : selected.label}
          </strong>
          <button type="button" onClick={() => choose()}>
            <X size={15} aria-hidden />
            {l('멘션 제거', 'Remove mention')}
          </button>
        </div>
      ) : (
        <>
          {target.editors && (
            <section className="mention-editors">
              <button type="button" disabled={busy} onClick={() => void search(true)}>
                <Users size={16} aria-hidden />
                {title}
              </button>
              <p>{scope}</p>
              {empty && (
                <p role="status">
                  {l('알림을 받을 공유 편집자가 없습니다.', 'No eligible shared editors.')}
                </p>
              )}
            </section>
          )}
          <p>
            {l(
              '이 댓글을 읽을 수 있는 회원의 표시 이름 전체로 찾습니다. 동명이인은 코드를 확인하세요.',
              'Enter the full display name of someone who can read this comment. Check the code for matching names.',
            )}
          </p>
          <div>
            <input
              aria-label={l('멘션할 표시 이름', 'Display name to mention')}
              autoComplete="off"
              maxLength={100}
              value={name}
              autoFocus
              onChange={(e) => {
                request.current?.abort();
                pending(false);
                list(undefined);
                fail(false);
                noEditors(false);
                type(e.target.value);
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  void search();
                }
              }}
            />
            <button type="button" disabled={busy || !valid} onClick={() => void search()}>
              {l('회원 찾기', 'Search')}
            </button>
            <button type="button" onClick={() => choose()}>
              {l('취소', 'Cancel')}
            </button>
          </div>
          {busy && <p role="status">{l('찾는 중…', 'Searching…')}</p>}
          {failed && (
            <p role="alert">{l('이름과 권한을 확인하세요.', 'Check the name and your access.')}</p>
          )}
          {items?.length === 0 && (
            <p role="status">{l('멘션할 회원을 찾지 못했습니다.', 'No eligible member found.')}</p>
          )}
          {items?.map((item) => (
            <button type="button" key={item.choice} onClick={() => choose(item)}>
              {item.label}
            </button>
          ))}
        </>
      )}
      <small>
        {group && scope + ' '}
        {l('공유 권한은 바뀌지 않습니다.', 'Sharing permissions stay the same.')}
      </small>
    </fieldset>
  );
}
