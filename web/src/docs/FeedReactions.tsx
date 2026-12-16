import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Check, Heart, PartyPopper, ThumbsUp } from 'lucide-react';
import type { Page, PageControls } from './editor';
import type { ReactionKind } from './commands';
import './feed.css';

const choices = [
  ['like', ThumbsUp, '좋아요', 'Like'],
  ['heart', Heart, '응원해요', 'Support'],
  ['celebrate', PartyPopper, '축하해요', 'Celebrate'],
] as const;

export function FeedReactions({ row, view, ready, editable }: {
  row: Page; view: PageControls; ready: boolean; editable: boolean;
}) {
  const en = useTranslation().i18n.language === 'en';
  const [pending, wait] = useState<ReactionKind>();
  const [failed, fail] = useState(false);
  const disabled = !ready || Boolean(pending);
  function submit(kind: ReactionKind, active: boolean) {
    if (disabled || !editable || !row.sourceId || !row.rowId) return;
    wait(kind);
    fail(false);
    // 화면의 숫자와 내 선택은 승인 후 받은 스냅샷에서만 읽는다.
    if (!view.run({
      action: 'database', sourceId: row.sourceId,
      change: { action: 'setReaction', rowId: row.rowId, kind, active },
    }, error => {
      wait(undefined);
      fail(Boolean(error));
    })) {
      wait(undefined);
      fail(true);
    }
  }
  return <div role="group" className="db-feed-reactions" aria-label={en ? 'Reactions' : '반응'}>
    {choices.map(([kind, Icon, ko, english]) => {
      const item = row.reactions?.find(reaction => reaction.kind === kind);
      const mine = item?.mine ?? false;
      const label = en ? english : ko;
      const content = <>
        <Icon size={16} aria-hidden />
        <span>{label}</span> <b>{item?.count ?? 0}</b>
        {mine && <Check size={14} aria-hidden />}
      </>;
      return editable
        ? <button key={kind} aria-pressed={mine} aria-disabled={disabled} aria-busy={pending === kind}
            onClick={() => submit(kind, !mine)}>{content}</button>
        : <span key={kind} data-mine={mine}>{content}{mine && (en ? ' (You)' : ' (나)')}</span>;
    })}
    {!editable && <small>{en ? 'Read only' : '읽기 전용'}</small>}
    {failed && editable && <p role="alert">{en ? 'Check the latest reactions and try again.' : '최신 반응을 확인하고 다시 시도해 주세요.'}</p>}
  </div>;
}
