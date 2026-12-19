import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Ban, BookOpen, Flag, Leaf, Lightbulb, Palette, Star } from 'lucide-react';
import { Modal } from '../Common';
import type { PageStyle } from './commands';
import type { PageControls } from './editor';
import './page-style.css';

const defaults: PageStyle = { icon: 'none', cover: 'none', font: 'default', width: 'normal' };
const icons = { none: Ban, book: BookOpen, leaf: Leaf, star: Star, flag: Flag, bulb: Lightbulb };
const fields = ['icon', 'cover', 'font', 'width'] as const;
type Props = { view: PageControls; ready: boolean };

function Landscape({ cover }: { cover: PageStyle['cover'] }) {
  return (
    <svg
      className="page-landscape"
      data-cover={cover}
      viewBox="0 0 720 120"
      preserveAspectRatio="xMidYMid slice"
      aria-hidden
    >
      <rect width="720" height="120" fill="var(--sky-color)" />
      <circle cx="466" cy="49" r="29" fill="var(--sun-color)" />
      <path d="M0 50 Q110 4 236 53 T480 69 Q560 20 720 45 V120 H0Z" fill="var(--ridge-color)" />
      <path d="M0 57 Q70 87 220 72 T460 87 Q570 97 720 38 V120 H0Z" fill="var(--hill-color)" />
      <path d="M0 65 Q110 41 307 89 T720 61 V120 H0Z" fill="var(--shore-color)" />
      <path
        d="M358 36 q8 -5 15 1 q6 -9 15 -8 M405 24 q6 -4 10 1 q4 -6 10 -5"
        fill="none"
        stroke="var(--shore-color)"
        strokeWidth="2"
        strokeLinecap="round"
      />
    </svg>
  );
}

export function PageAppearance({ view, ready }: Props) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => (i18n.language === 'en' ? en : ko);
  const title = label('페이지 꾸미기', 'Customize page');
  const [seq, open] = useState<number>();
  const selected = view.pageStyle ?? defaults;
  const [draft, setDraft] = useState(selected);
  const [saving, save] = useState(false);
  const [failed, fail] = useState(false);
  const stale = seq !== view.headSeq;
  const changed = fields.some((field) => draft[field] !== selected[field]);
  const Icon = icons[selected.icon];
  const names = {
    icon: label('아이콘', 'Icon'),
    cover: label('커버', 'Cover'),
    font: label('글꼴', 'Font'),
    width: label('본문 폭', 'Body width'),
  };
  const none = label('없음', 'None');
  const choices = {
    icon: {
      none,
      book: label('책', 'Book'),
      leaf: label('잎', 'Leaf'),
      star: label('별', 'Star'),
      flag: label('깃발', 'Flag'),
      bulb: label('전구', 'Light bulb'),
    },
    cover: {
      none,
      sea: label('바다', 'Sea'),
      forest: label('숲', 'Forest'),
      sunset: label('노을', 'Sunset'),
    },
    font: {
      default: label('기본', 'Default'),
      serif: label('명조', 'Serif'),
      mono: label('고정폭', 'Mono'),
    },
    width: {
      narrow: label('좁게', 'Narrow'),
      normal: label('기본', 'Default'),
      wide: label('넓게', 'Wide'),
    },
  } satisfies { [K in keyof PageStyle]: Record<PageStyle[K], string> };

  function submit() {
    if (saving || !ready || !changed || stale || !view.canEdit) return;
    fail(false);
    if (
      view.run({ action: 'setPageStyle', style: draft }, (error) => {
        save(false);
        if (error) fail(true);
        else open(undefined);
      })
    )
      save(true);
    else fail(true);
  }

  if (!view.canEdit && !view.pageStyle) return null;
  return (
    <>
      <div className="page-style" data-width={selected.width} data-font={selected.font}>
        {selected.cover !== 'none' && <Landscape cover={selected.cover} />}
        {selected.icon !== 'none' && (
          <span className="page-emblem">
            <Icon size={28} aria-hidden />
          </span>
        )}
        {view.canEdit && (
          <button
            type="button"
            disabled={!ready || saving}
            aria-haspopup="dialog"
            onClick={() => {
              setDraft(selected);
              fail(false);
              open(view.headSeq);
            }}
          >
            <Palette size={16} aria-hidden />
            {title}
          </button>
        )}
      </div>
      {seq !== undefined &&
        view.canEdit &&
        createPortal(
          <Modal title={title} close={() => open(undefined)}>
            <form
              className="page-design"
              onSubmit={(event) => {
                event.preventDefault();
                submit();
              }}
            >
              <p className="style-hint">
                {label(
                  '이 페이지를 보는 모든 회원에게 적용됩니다.',
                  'Everyone who opens this page will see these changes.',
                )}
              </p>
              {fields.map((field) => (
                <fieldset key={field} disabled={saving || stale}>
                  <legend>{names[field]}</legend>
                  <div className={'style-' + field}>
                    {Object.entries(choices[field]).map(([value, name]) => {
                      const Symbol = field === 'icon' && icons[value as PageStyle['icon']];
                      return (
                        <label
                          key={value}
                          title={name}
                          data-font={field === 'font' ? value : undefined}
                        >
                          <input
                            type="radio"
                            name={field}
                            value={value}
                            checked={draft[field] === value}
                            aria-label={name}
                            onChange={() => setDraft({ ...draft, [field]: value })}
                          />
                          {Symbol ? (
                            <Symbol size={20} aria-hidden />
                          ) : (
                            <>
                              {field === 'cover' && value !== 'none' && (
                                <Landscape cover={value as PageStyle['cover']} />
                              )}
                              {name}
                            </>
                          )}
                        </label>
                      );
                    })}
                  </div>
                </fieldset>
              ))}
              {stale && !saving ? (
                <p role="alert">
                  {label(
                    '페이지가 변경되었습니다. 닫고 다시 열어 주세요.',
                    'The page changed. Close and reopen this dialog.',
                  )}
                </p>
              ) : (
                failed && (
                  <p role="alert">
                    {label(
                      '저장하지 못했습니다. 다시 시도해 주세요.',
                      'Could not save. Try again.',
                    )}
                  </p>
                )
              )}
              <div className="style-actions">
                <button type="button" disabled={saving || stale} onClick={() => setDraft(defaults)}>
                  {label('기본값으로', 'Reset')}
                </button>
                <button
                  className="drive-btn primary"
                  disabled={saving || !ready || !changed || stale}
                >
                  {saving ? label('저장 중', 'Saving') : label('저장', 'Save')}
                </button>
              </div>
            </form>
          </Modal>,
          document.body,
        )}
    </>
  );
}
