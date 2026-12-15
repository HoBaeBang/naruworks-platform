-- 원본 페이지의 직속 부모 본문에 표를 표시한다. 위치와 순서는 기존 페이지 트리를 따른다.
ALTER TABLE docs_databases ADD COLUMN is_inline boolean NOT NULL DEFAULT false;
