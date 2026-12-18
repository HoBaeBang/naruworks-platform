import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { UsersRound } from 'lucide-react';
import { Modal } from '../Common';
import type { LivePerson } from './editor';
import './presence.css';

export function Presence({ people }: { people: LivePerson[] }) {
  const [open, show] = useState(false);
  const en = useTranslation().i18n.language === 'en';
  const title = en ? 'People on this page' : '이 페이지 접속자';
  const total = people.reduce((sum, p) => sum + p.connections, 0);
  const count = (n: number) =>
    en ? n + (n === 1 ? ' connection' : ' connections') : '연결 ' + n + '개';
  return (
    <>
      <button
        type="button"
        className="doc-presence"
        aria-label={title}
        aria-haspopup="dialog"
        title={title}
        onClick={() => show(true)}
      >
        <UsersRound size={17} aria-hidden />
        {people.length > 999 ? '999+' : people.length}
      </button>
      {open &&
        createPortal(
          <Modal title={title} close={() => show(false)}>
            <div className="doc-roster">
              <p role="status">
                {en
                  ? people.length + (people.length === 1 ? ' person' : ' people')
                  : people.length + '명'}{' '}
                · {count(total)}
              </p>
              <ul>
                {people.map((p, i) => {
                  const name = p.name || (en ? 'Member' : '회원');
                  return (
                    <li key={i}>
                      <span aria-hidden>{Array.from(name)[0]}</span>
                      <bdi>
                        {name}
                        {p.mine && <strong>{en ? 'You' : '나'}</strong>}
                      </bdi>
                      <small>{count(p.connections)}</small>
                    </li>
                  );
                })}
              </ul>
              <p>
                {en
                  ? 'Each tab or device on this page counts as a connection.'
                  : '같은 회원이 이 페이지를 연 탭과 기기를 각각 연결로 셉니다.'}
              </p>
            </div>
          </Modal>,
          document.body,
        )}
    </>
  );
}
