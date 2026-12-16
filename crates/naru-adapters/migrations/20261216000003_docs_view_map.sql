-- 일정과 지도는 한 보기에 동시에 쓰이지 않으므로 규칙 순번은 기존 범위를 유지한다.
ALTER TABLE docs_views
    DROP CONSTRAINT docs_views_kind_check,
    ADD CONSTRAINT docs_views_kind_check CHECK (
        kind IN ('table','list','gallery','board','calendar','timeline','bar','line','donut','number','dashboard','map')
    );

ALTER TABLE docs_view_rules
    DROP CONSTRAINT docs_view_rules_operator_check,
    ADD CONSTRAINT docs_view_rules_operator_check CHECK (
        operator IN ('empty','present','contains','equals','gt','lt','has','checked','unchecked')
        OR (color IS NULL AND argument='' AND (
            operator IN ('asc','desc','group','count') OR
            (operator='pin' AND kind IN ('location','place')) OR
            (operator='schedule' AND kind IN ('date','dateRange')) OR
            (operator IN ('sum','average','min','max') AND kind IN ('number','autoNumber','formula','rollup'))
        ))
    );

CREATE UNIQUE INDEX docs_view_pin ON docs_view_rules(document_id,source_id,view_id)
    WHERE operator='pin';
