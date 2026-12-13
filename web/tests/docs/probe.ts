// 두 브라우저가 동일한 최초 스냅샷을 공유한다. 입력에는 실제 편집기와 IME 이벤트를 사용한다.
import { Schema } from 'prosemirror-model';
import { EditorState } from 'prosemirror-state';
import { EditorView } from 'prosemirror-view';
import { ySyncPlugin } from 'y-prosemirror';
import * as Y from 'yjs';

const schema = new Schema({
  nodes: {
    doc: { content: 'paragraph+' },
    paragraph: { content: 'text*', parseDOM: [{ tag: 'p' }], toDOM: () => ['p', 0] },
    text: {},
  },
});

function open(snapshot?: number[]) {
  const doc = new Y.Doc();
  const fragment = doc.getXmlFragment('title');
  const blocks = doc.getMap<Y.Map<string>>('blocks');
  if (snapshot) Y.applyUpdate(doc, Uint8Array.from(snapshot));
  else {
    fragment.insert(0, [new Y.XmlElement('paragraph')]);
    const block = new Y.Map<string>();
    blocks.set('note', block);
    block.set('parent', 'root');
    block.set('body', '회의록');
  }
  const view = new EditorView(document.getElementById('editor'), {
    state: EditorState.create({ schema, plugins: [ySyncPlugin(fragment)] }),
    attributes: { 'aria-label': '문서 제목', role: 'textbox' },
  });
  // 조합 중 원격 변경으로 DOM을 교체하면 확정 전 한글이 사라질 수 있다.
  const pending: Uint8Array[] = [];
  let composing = false;
  view.dom.addEventListener('compositionstart', () => {
    composing = true;
  });
  view.dom.addEventListener('compositionend', () => {
    // 마지막 input과 편집기의 DOM 반영을 마친 다음 적용한다.
    setTimeout(() => {
      if (view.composing) return;
      composing = false;
      for (const update of pending.splice(0)) Y.applyUpdate(doc, update);
    }, 0);
  });

  return {
    title: () => view.state.doc.textContent,
    pending: () => pending.length,
    vector: () => Array.from(Y.encodeStateVector(doc)),
    changes: (vector?: number[]) =>
      Array.from(Y.encodeStateAsUpdate(doc, vector && Uint8Array.from(vector))),
    receive: (update: number[]) => {
      const bytes = Uint8Array.from(update);
      if (composing) pending.push(bytes);
      else Y.applyUpdate(doc, bytes);
    },
    move: () => blocks.get('note')?.set('parent', 'archive'),
    remove: () => blocks.delete('note'),
    tree: () => blocks.toJSON(),
  };
}
declare global {
  interface Window {
    openProbe: typeof open;
    probe: ReturnType<typeof open>;
  }
}
window.openProbe = open;
