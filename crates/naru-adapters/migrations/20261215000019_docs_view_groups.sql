-- 기존 필터와 정렬의 순번·조건은 유지한다. 그룹 1개와 집계·색 규칙을 각각 8개까지 추가한다.
ALTER TABLE docs_view_rules
    DROP CONSTRAINT docs_view_rules_position_check,
    DROP CONSTRAINT docs_view_rules_operator_check,
    ADD COLUMN color TEXT CHECK (color IN ('blue','green','amber','red','purple')),
    ADD CONSTRAINT docs_view_rules_position_check CHECK (position BETWEEN 0 AND 32),
    ADD CONSTRAINT docs_view_rules_operator_check CHECK (
        operator IN ('empty','present','contains','equals','gt','lt','has','checked','unchecked')
        OR (color IS NULL AND argument='' AND (
            operator IN ('asc','desc','group','count') OR
            (operator IN ('sum','average','min','max') AND kind IN ('number','autoNumber','formula','rollup'))
        ))
    );

CREATE UNIQUE INDEX docs_view_group ON docs_view_rules(document_id,source_id,view_id)
    WHERE operator='group';
CREATE UNIQUE INDEX docs_view_aggregates ON docs_view_rules(document_id,source_id,view_id,property_id,operator)
    WHERE operator IN ('count','sum','average','min','max');
