-- 날짜 기준은 그룹 기준과 별개다. 기존 보기와 규칙의 순번은 유지한다.
ALTER TABLE docs_views
    DROP CONSTRAINT docs_views_kind_check,
    ADD CONSTRAINT docs_views_kind_check CHECK (kind IN ('table','list','gallery','board','calendar','timeline'));

ALTER TABLE docs_view_rules
    DROP CONSTRAINT docs_view_rules_position_check,
    DROP CONSTRAINT docs_view_rules_operator_check,
    ADD CONSTRAINT docs_view_rules_position_check CHECK (position BETWEEN 0 AND 33),
    ADD CONSTRAINT docs_view_rules_operator_check CHECK (
        operator IN ('empty','present','contains','equals','gt','lt','has','checked','unchecked')
        OR (color IS NULL AND argument='' AND (
            operator IN ('asc','desc','group','count') OR
            (operator='schedule' AND kind IN ('date','dateRange')) OR
            (operator IN ('sum','average','min','max') AND kind IN ('number','autoNumber','formula','rollup'))
        ))
    );

CREATE UNIQUE INDEX docs_view_schedule ON docs_view_rules(document_id,source_id,view_id)
    WHERE operator='schedule';
