-- 기존 표 보기의 ID와 조건을 유지한다. 보드 기준은 기존 group 규칙에 저장한다.
ALTER TABLE docs_views
    DROP CONSTRAINT docs_views_kind_check,
    ADD CONSTRAINT docs_views_kind_check CHECK (kind IN ('table','list','gallery','board'));
