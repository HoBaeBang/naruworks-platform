import type { Paragraph, SourceKind } from './paragraph';
import type { Operation } from './commands';
import { button, label } from './selection';
import { preview } from './preview';

const languages: Record<string, string> = {
  plaintext: 'Plain text',
  typescript: 'TypeScript',
  javascript: 'JavaScript',
  python: 'Python',
  rust: 'Rust',
  sql: 'SQL',
  json: 'JSON',
  bash: 'Bash',
};
function title(kind: SourceKind) {
  return {
    code: label('코드 블록', 'Code block'),
    math: label('수식', 'Equation'),
    mermaid: label('Mermaid 다이어그램', 'Mermaid diagram'),
  }[kind];
}
function node<K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text = '') {
  const el = document.createElement(tag);
  el.className = cls;
  el.textContent = text;
  return el;
}
export type OpenSource = (p: Paragraph, kind: SourceKind) => void;
export function sourceView(p: Paragraph, kind: SourceKind, editable: boolean, open: OpenSource) {
  const card = node('div', 'doc-source');
  card.tabIndex = 0;
  const bar = node('div', 'source-bar');
  const badge = node(
    'strong',
    '',
    p.language ? languages[p.language] : kind === 'math' ? 'LaTeX' : 'Mermaid',
  );
  bar.append(badge);
  if (editable) {
    const edit = label('원문 편집', 'Edit source');
    const action = button(edit, edit);
    action.onclick = () => open(p, kind);
    bar.append(action);
  }
  const host = node('div');
  card.append(bar, host);
  if (kind !== 'code') {
    const details = node('details');
    details.append(node('summary', '', label('원문 보기', 'View source')), node('pre', '', p.text));
    card.append(details);
  }
  void preview(host, kind, p.text, p.language);
  return card;
}

export function bindSources(
  issue: (p: Paragraph, op: Operation) => void,
  locked: () => boolean,
  signal: AbortSignal,
) {
  let active: { close: () => void; dirty: () => boolean; reject: () => void } | undefined;
  function close() {
    active?.close();
    active = undefined;
  }
  signal.addEventListener('abort', close, { once: true });
  function open(p: Paragraph, kind: SourceKind) {
    if (active || locked() || !p.view.editable || !p.row.isConnected || !p.id) return;
    const original = { kind: p.row.dataset.kind, text: p.text, language: p.language };
    const dialog = node('dialog', 'table-editor source-editor');
    dialog.setAttribute('aria-label', title(kind));
    const header = node('div', 'table-heading');
    header.append(node('h2', '', title(kind)));
    const language = node('select');
    if (kind === 'code') {
      language.setAttribute('aria-label', label('코드 언어', 'Code language'));
      for (const [value, name] of Object.entries(languages)) language.add(new Option(name, value));
      language.value = original.language ?? 'plaintext';
      header.append(language);
    } else header.append(node('span', '', kind === 'math' ? 'LaTeX' : 'Mermaid'));
    const grid = node('div', 'source-grid');
    const input = node('textarea');
    input.spellcheck = false;
    input.autocapitalize = 'off';
    input.value = original.text;
    input.placeholder = {
      math: 'E = mc^2',
      code: 'const sum = (a, b) => a + b;',
      mermaid: 'flowchart LR\n  A --> B',
    }[kind];
    const caption = label('원문', 'Source');
    input.setAttribute('aria-label', caption);
    const left = node('label', '', caption);
    left.append(input);
    const right = node('div', '', label('미리보기', 'Preview'));
    const host = node('div', 'source-host');
    right.append(host);
    grid.append(left, right);
    const status = node('p');
    status.setAttribute('role', 'alert');
    const footer = node('div', 'table-actions');
    const cancelText = label('취소', 'Cancel'),
      saveText = label('원문 저장', 'Save source');
    const cancel = button(cancelText, cancelText),
      save = button(saveText, saveText);
    footer.append(cancel, save);
    dialog.append(header, grid);
    if (kind !== 'code')
      dialog.append(
        node(
          'p',
          '',
          label(
            '구문 오류가 있어도 원문을 저장하고 다시 편집할 수 있습니다.',
            'You can save and edit the source even with syntax errors.',
          ),
        ),
      );
    dialog.append(status, footer);
    const dirty = () =>
      input.value !== original.text ||
      language.value !== (original.language ?? (kind === 'code' ? 'plaintext' : ''));
    function back() {
      close();
      if (p.row.isConnected) p.focus(p.text.length);
    }
    cancel.onclick = () => {
      if (!dirty() || confirm(label('편집한 원문을 버릴까요?', 'Discard your changes?'))) back();
    };
    dialog.oncancel = (e) => {
      e.preventDefault();
      cancel.click();
    };
    let timer: number;
    const render = () => preview(host, kind, input.value, language.value);
    input.oninput = language.onchange = () => {
      clearTimeout(timer);
      timer = window.setTimeout(render, 220);
    };
    function wait(value: boolean) {
      cancel.disabled = save.disabled = input.readOnly = language.disabled = value;
      save.textContent = value ? label('저장 중', 'Saving') : saveText;
    }
    function reject() {
      wait(false);
      status.textContent = label(
        '문서가 변경되었거나 저장할 수 없습니다. 입력한 원문을 복사해 두고 다시 열어 주세요.',
        'Unable to save. Copy your draft before reopening.',
      );
    }
    save.onclick = () => {
      if (
        locked() ||
        !p.row.isConnected ||
        p.row.hidden ||
        !p.view.editable ||
        original.text !== p.text ||
        original.language !== p.language ||
        original.kind !== p.row.dataset.kind
      )
        return reject();
      if (new TextEncoder().encode(input.value).length > 65536) {
        status.textContent = label(
          '원문은 65,536바이트까지 저장할 수 있습니다.',
          'Source is limited to 65,536 bytes.',
        );
        return;
      }
      if (original.kind === kind && !dirty()) return back();
      wait(true);
      issue(p, {
        action: 'setSource',
        kind,
        text: input.value,
        language: language.value || undefined,
      });
    };
    active = {
      close: () => {
        clearTimeout(timer);
        dialog.close();
        dialog.remove();
      },
      dirty,
      reject,
    };
    document.body.append(dialog);
    dialog.showModal();
    input.focus();
    void render();
  }
  return { open, close, reject: () => active?.reject(), dirty: () => Boolean(active?.dirty()) };
}
