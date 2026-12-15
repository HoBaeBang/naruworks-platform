-- 위젯에는 차트 종류와 해당 보기의 집계 순번만 둔다. 속성 참조는 기존 규칙의 외래 키가 관리한다.
ALTER TABLE docs_views
    ADD COLUMN widgets JSONB NOT NULL DEFAULT '[]'::jsonb,
    DROP CONSTRAINT docs_views_kind_check,
    ADD CONSTRAINT docs_views_kind_check CHECK (
        kind IN ('table','list','gallery','board','calendar','timeline','bar','line','donut','number','dashboard')
    ),
    ADD CONSTRAINT docs_view_widgets_check CHECK (
        (kind='dashboard' AND jsonb_array_length(widgets) BETWEEN 1 AND 8)
        OR (kind<>'dashboard' AND widgets='[]'::jsonb)
    );
