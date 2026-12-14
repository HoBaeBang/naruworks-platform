-- 자손의 기존 상태와 부모·순서를 그대로 두고 읽을 때 상위 상태를 반영한다.
ALTER TABLE docs_pages ADD COLUMN state TEXT NOT NULL DEFAULT 'active'
    CHECK (state IN ('active', 'locked', 'archived', 'trashed'));
