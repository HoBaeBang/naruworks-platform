import { mountEditor } from '../../src/docs/editor';
mountEditor(
  document.querySelector<HTMLElement>('#editor')!,
  location.hash.slice(1),
  '',
  () => {},
  (state) => {
    document.querySelector('output')!.value = state;
  },
  (seq) => {
    document.documentElement.dataset.remote = String(seq);
  },
);
