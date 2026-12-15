-- 차트는 기존 집계·그룹 규칙을 참조한다. 결과 값은 저장하지 않는다.
ALTER TABLE docs_views
    DROP CONSTRAINT docs_views_kind_check,
    ADD CONSTRAINT docs_views_kind_check CHECK (
        kind IN ('table','list','gallery','board','calendar','timeline','bar','line','donut','number')
    );
