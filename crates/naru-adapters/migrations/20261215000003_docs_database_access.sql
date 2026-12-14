-- 기존 원본은 드라이브 편집자가 구조도 변경할 수 있다. 구조 잠금과 별도로 보존한다.
ALTER TABLE docs_databases
    ADD COLUMN shared_structure_editable BOOLEAN NOT NULL DEFAULT TRUE;
