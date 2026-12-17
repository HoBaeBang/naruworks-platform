import { type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { palette, textFormats } from './inlineFormats';
import type { InlineMark } from './paragraph';
import type { TextAnchor } from './threadSelection';

export type SuggestedFormat = { kind: string; value?: string; remove: boolean };

function isColor(kind: string) {
  return kind === 'color' || kind === 'highlight';
}
export function changesFormat(anchor: TextAnchor, marks: InlineMark[], format: SuggestedFormat) {
  const same = marks.filter(
    (m) => m.kind === format.kind && m.start < anchor.end && m.end > anchor.start,
  );
  return format.remove
    ? same.length > 0
    : !same.some(
        (m) =>
          m.start <= anchor.start && m.end >= anchor.end && (m.value ?? undefined) === format.value,
      );
}

function useLabel() {
  const en = useTranslation().i18n.language === 'en';
  return (ko: string, english: string) => (en ? english : ko);
}

export function formatLabel(format: SuggestedFormat, l: ReturnType<typeof useLabel>) {
  const entry = textFormats.find(([kind]) => kind === format.kind);
  const name = entry ? l(entry[2], entry[3]) : l('서식', 'Format');
  const selected = palette.find(([value]) => value === format.value);
  const tint = selected ? ' · ' + l(selected[1], selected[0]) : '';
  return format.remove
    ? l(name + ' 해제', 'Remove ' + name)
    : l(name + ' 지정', 'Apply ' + name) + tint;
}

export function FormatEditor({
  format,
  set,
  disabled,
}: {
  format: SuggestedFormat;
  set: (f: SuggestedFormat) => void;
  disabled: boolean;
}) {
  const l = useLabel();
  const { kind, remove, value } = format;
  const pick = (next: string, clear: boolean) =>
    set({
      kind: next,
      remove: clear,
      value: !clear && isColor(next) ? (value ?? palette[0][0]) : undefined,
    });
  return (
    <fieldset className="format-options" disabled={disabled}>
      <legend>{l('서식 변경', 'Formatting change')}</legend>
      <label>
        {l('서식 종류', 'Format type')}
        <select value={kind} onChange={(e) => pick(e.target.value, remove)}>
          {textFormats.map(([key, , ko, en]) => (
            <option key={key} value={key}>
              {l(ko, en)}
            </option>
          ))}
        </select>
      </label>
      <div role="group" aria-label={l('변경 방법', 'Change type')}>
        {[false, true].map((clear) => (
          <button
            type="button"
            key={String(clear)}
            aria-pressed={remove === clear}
            onClick={() => pick(kind, clear)}
          >
            {clear ? l('해제', 'Remove') : l('지정', 'Apply')}
          </button>
        ))}
      </div>
      {!remove && isColor(kind) && (
        <div className="format-comparison" role="group" aria-label={l('색상', 'Color')}>
          {palette.map(([color, ko]) => (
            <button
              key={color}
              type="button"
              aria-pressed={value === color}
              onClick={() => set({ ...format, value: color })}
            >
              <span aria-hidden data-color={color}>
                ●
              </span>
              {l(ko, color)}
            </button>
          ))}
        </div>
      )}
    </fieldset>
  );
}

// 이전·이후를 동일한 글자 경계에서 나눈다. 링크와 멘션의 실제 주소는 렌더링하지 않는다.
function styled(text: string, marks: InlineMark[]) {
  return marks.reduce<ReactNode>((children, m) => {
    switch (m.kind) {
      case 'bold':
        return <strong>{children}</strong>;
      case 'italic':
        return <em>{children}</em>;
      case 'underline':
        return <u>{children}</u>;
      case 'strike':
        return <s>{children}</s>;
      case 'code':
        return <code>{children}</code>;
      case 'color':
        return <span data-color={m.value}>{children}</span>;
      case 'highlight':
        return <span data-highlight={m.value}>{children}</span>;
      default:
        return children;
    }
  }, text);
}
export function FormatPreview({
  anchor,
  marks,
  format,
}: {
  anchor: TextAnchor;
  marks: InlineMark[];
  format: SuggestedFormat;
}) {
  const l = useLabel();
  const { start, end, quote } = anchor;
  const current = marks.filter((m) => m.start < end && start < m.end);
  const cuts = [
    ...new Set([
      start,
      end,
      ...current.flatMap((m) => [Math.max(m.start, start), Math.min(m.end, end)]),
    ]),
  ].sort((a, b) => a - b);
  const replacement = { start, end, kind: format.kind, value: format.value ?? null };
  return (
    <section aria-label={l('서식 미리보기', 'Formatting preview')} className="format-comparison">
      {[false, true].map((after) => (
        <div key={String(after)}>
          <small>{after ? l('제안', 'Proposed') : l('현재', 'Current')}</small>
          <blockquote>
            {cuts.slice(1).map((to, index) => {
              const from = cuts[index];
              const active = current.filter(
                (m) => m.start <= from && m.end >= to && (!after || m.kind !== format.kind),
              );
              if (after && !format.remove) active.push(replacement);
              return (
                <span key={from}>{styled(quote.slice(from - start, to - start), active)}</span>
              );
            })}
          </blockquote>
        </div>
      ))}
    </section>
  );
}
