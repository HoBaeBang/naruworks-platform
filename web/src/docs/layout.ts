import type { Operation } from './commands';
import type { Paragraph } from './paragraph';
import { button, label } from './selection';
import './layout.css';

export type LayoutOperation =
  | { action: 'wrapColumns' | 'wrapTabs' | 'unwrapLayout' | 'afterLayout' | 'removePanel' }
  | { action: 'addPanel' | 'renamePanel'; name: string }
  | { action: 'moveIntoPanel'; panel: string };

export const layoutAction = (op?: { action: string }) =>
  !!op &&
  [
    'wrapColumns',
    'wrapTabs',
    'unwrapLayout',
    'afterLayout',
    'removePanel',
    'addPanel',
    'renamePanel',
    'moveIntoPanel',
  ].includes(op.action);

// 탭 선택은 브라우저마다 유지하고 문서에는 저장하지 않는다.
export function layouts(
  issue: (p: Paragraph, op: Operation) => void,
  locked: () => boolean,
  refresh: () => void,
) {
  const drafts = new Map<string, string>();
  const selected = new Map<string, string>();
  const reveal = new Map<string, () => void>();
  let shells: HTMLElement[] = [];
  function reset() {
    for (const shell of shells) shell.replaceWith(...shell.querySelectorAll('.doc-block'));
    shells = [];
    reveal.clear();
  }
  function render(list: Paragraph[], editable: boolean, activate?: string) {
    if (!editable) drafts.clear();
    if (drafts.size) {
      const live = new Set(list.map((p) => p.id));
      for (const id of drafts.keys()) if (!live.has(id)) drafts.delete(id);
    }
    const roots = list.filter(
      (p) => p.row.dataset.kind === 'tabs' || p.row.dataset.kind === 'columns',
    );
    const active = new Set(roots.map((p) => p.id));
    for (const id of selected.keys()) if (!active.has(id)) selected.delete(id);
    const blocked = () => locked() || list.some((p) => p.composing);
    for (const root of roots) {
      const tabs = root.row.dataset.kind === 'tabs';
      const start = list.indexOf(root);
      let end = start + 1;
      while (end < list.length && list[end].depth > 0) end++;
      const group = list.slice(start + 1, end);
      const panels = group.filter((p) => p.parentId === root.id);
      const bar = document.createElement('div');
      bar.className = 'doc-marker layout-bar';
      root.row.append(bar);
      const strip = document.createElement('div');
      strip.className = 'layout-strip';
      if (tabs) {
        strip.setAttribute('role', 'tablist');
        strip.setAttribute('aria-label', label('본문 탭', 'Content tabs'));
      } else strip.textContent = label(panels.length + '단', panels.length + ' columns');
      bar.append(strip);
      const shell = document.createElement('div');
      shell.className = tabs ? 'layout-panels' : 'layout-panels columns';
      shells.push(shell);
      root.row.after(shell);
      const entries = panels.map((p, i) => {
        const region = document.createElement('section');
        region.id = 'panel-' + crypto.randomUUID();
        region.className = 'layout-panel';
        const title = button(p.text, p.text);
        title.id = 'label-' + region.id;
        region.setAttribute('aria-labelledby', title.id);
        if (tabs) {
          title.setAttribute('role', 'tab');
          title.setAttribute('aria-controls', region.id);
          region.setAttribute('role', 'tabpanel');
          region.tabIndex = 0;
          strip.append(title);
        } else {
          const name = document.createElement('strong');
          name.id = title.id;
          name.textContent = p.text;
          region.append(name);
        }
        const rows = group.slice(
          group.indexOf(p),
          panels[i + 1] ? group.indexOf(panels[i + 1]) : undefined,
        );
        region.append(...rows.map((row) => row.row));
        shell.append(region);
        return { p, title, region, rows };
      });
      function select(index: number, focus = false) {
        const item = entries[index];
        if (!item) return;
        selected.set(root.id, item.p.id);
        for (const entry of entries) {
          const current = item === entry;
          entry.title.tabIndex = current ? 0 : -1;
          entry.title.setAttribute('aria-selected', String(current));
          entry.region.hidden = !current;
        }
        if (focus) item.title.focus({ preventScroll: true });
        if (focus) item.title.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      }
      if (tabs) {
        for (const [i, { title, p }] of entries.entries()) {
          reveal.set(p.id, () => select(i));
          title.onclick = () => {
            if (!blocked()) {
              select(i, true);
              refresh();
            }
          };
          title.onkeydown = (e) => {
            const n = entries.length;
            const to = (
              {
                Home: 0,
                End: n - 1,
                ArrowLeft: (i + n - 1) % n,
                ArrowRight: (i + 1) % n,
              } as Record<string, number>
            )[e.key];
            if (to === undefined || blocked()) return;
            e.preventDefault();
            select(to, true);
            refresh();
          };
        }
        const target =
          entries.find((e) => e.rows.some((r) => r.id === activate))?.p.id ?? selected.get(root.id);
        select(
          Math.max(
            0,
            panels.findIndex((p) => p.id === target),
          ),
          !!activate && target === activate,
        );
      }
      if (!editable) continue;
      const noun = tabs ? label('탭', 'Tab') : label('단', 'Column');
      const add = button('＋', tabs ? label('탭 추가', 'Add tab') : label('단 추가', 'Add column'));
      add.disabled = panels.length >= (tabs ? 12 : 4);
      add.onclick = () => {
        if (blocked()) return;
        let n = panels.length + 1;
        while (panels.some((p) => p.text === String(n))) n++;
        issue(root, { action: 'addPanel', name: String(n) });
      };
      const edit = button(
        '•••',
        tabs ? label('탭 관리', 'Manage tabs') : label('다단 관리', 'Manage columns'),
      );
      edit.setAttribute('aria-expanded', 'false');
      bar.append(add, edit);
      const tools = document.createElement('div');
      tools.className = 'layout-tools';
      tools.hidden = true;
      bar.after(tools);
      edit.onclick = () => {
        tools.hidden = !tools.hidden;
        edit.setAttribute('aria-expanded', String(!tools.hidden));
        if (!tools.hidden) tools.querySelector('input')?.focus();
      };
      tools.onkeydown = (e) => {
        if (e.key === 'Escape') {
          tools.hidden = true;
          edit.setAttribute('aria-expanded', 'false');
          edit.focus();
        }
      };
      function action(
        host: HTMLElement,
        text: string,
        name: string,
        row: Paragraph,
        op: Operation,
        disabled = false,
      ) {
        const el = button(text, name);
        el.disabled = disabled;
        el.onclick = () => {
          if (!blocked()) issue(row, op);
        };
        host.append(el);
      }
      for (const [i, p] of panels.entries()) {
        const line = document.createElement('form');
        const input = document.createElement('input');
        input.setAttribute('aria-label', noun + ' ' + (i + 1) + label(' 이름', ' name'));
        input.maxLength = 80;
        if (drafts.get(p.id) === p.text) drafts.delete(p.id);
        input.value = drafts.get(p.id) ?? p.text;
        input.oninput = () => {
          if (input.value === p.text) drafts.delete(p.id);
          else drafts.set(p.id, input.value);
        };
        input.required = true;
        const save = button(label('저장', 'Save'), p.text + label(' 이름 저장', ' save name'));
        save.type = 'submit';
        line.onsubmit = (e) => {
          e.preventDefault();
          const name = input.value.trim();
          if (name && !blocked() && name !== p.text) {
            drafts.set(p.id, name);
            issue(p, { action: 'renamePanel', name });
          }
        };
        line.append(input, save);
        action(
          line,
          '←',
          p.text + label(' 왼쪽 이동', ' move left'),
          p,
          { action: 'move', position: list.indexOf(panels[i - 1]) },
          i === 0,
        );
        action(
          line,
          '→',
          p.text + label(' 오른쪽 이동', ' move right'),
          p,
          { action: 'move', position: list.indexOf(panels[i + 1]) },
          i === panels.length - 1,
        );
        action(
          line,
          '×',
          p.text + label(' 삭제 후 이웃에 본문 합치기', ' remove and merge content'),
          p,
          { action: 'removePanel' },
          panels.length <= (tabs ? 1 : 2),
        );
        tools.append(line);
      }
      const note = document.createElement('small');
      note.textContent = label(
        '×를 누르면 본문을 이웃에 합칩니다. 묶음을 해제하면 본문만 순서대로 남습니다.',
        '× merges content into a neighbor. Ungroup keeps all blocks in reading order.',
      );
      tools.append(note);
      const commands = document.createElement('div');
      const groupAction = (ko: string, en: string, op: Operation, disabled = false) => {
        const text = label(ko, en);
        action(commands, text, text, root, op, disabled);
      };
      let prev = start - 1;
      while (prev >= 0 && list[prev].depth !== 0) prev--;
      groupAction('위로 이동', 'Move up', { action: 'move', position: prev }, prev < 0);
      groupAction(
        '아래로 이동',
        'Move down',
        { action: 'move', position: end },
        end >= list.length,
      );
      groupAction('묶음 복제', 'Duplicate group', {
        action: 'batch',
        command: 'duplicate',
        ids: [root.id],
      });
      groupAction('묶음 아래에 추가', 'Add below group', { action: 'afterLayout' });
      groupAction('묶음 해제', 'Ungroup', { action: 'unwrapLayout' });
      tools.append(commands);
    }
  }
  return { render, reset, reveal: (id: string) => reveal.get(id)?.() };
}
