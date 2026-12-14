-- 기존 원본은 계속 편집할 수 있다. 구조 잠금은 페이지 잠금과 독립적이다.
ALTER TABLE docs_databases
    ADD COLUMN structure_locked BOOLEAN NOT NULL DEFAULT FALSE;
