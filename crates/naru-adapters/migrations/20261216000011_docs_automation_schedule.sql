-- 기존 셀 수정 규칙의 ID와 지문을 유지한다. 날짜 도래 시에는 새 행을 만들 수 없다.
ALTER TABLE docs_automations
    ADD COLUMN template_id UUID,
    ADD COLUMN template_seq BIGINT,
    ADD COLUMN due_minute INTEGER,
    ADD COLUMN eligible_from DATE,
    ADD COLUMN last_deferred_at TIMESTAMPTZ,
    ALTER COLUMN field_id DROP NOT NULL,
    ALTER COLUMN field_kind DROP NOT NULL,
    DROP CONSTRAINT docs_automations_check1,
    DROP CONSTRAINT docs_automations_check2,
    ADD CONSTRAINT docs_automation_value CHECK (template_id IS NOT NULL
        OR (field_kind IN ('status','select') AND option_id IS NOT NULL AND argument='')
        OR (field_kind IN ('checkbox','number','text') AND option_id IS NULL AND char_length(argument) BETWEEN 1 AND 2048)),
    ADD CONSTRAINT docs_automation_template FOREIGN KEY(document_id,source_id,template_id)
        REFERENCES docs_row_templates(document_id,source_id,id),
    ADD CONSTRAINT docs_automation_action CHECK (
        (field_id IS NOT NULL AND field_kind IS NOT NULL AND field_id IS DISTINCT FROM watch_id
         AND template_id IS NULL AND template_seq IS NULL)
        OR (field_id IS NULL AND field_kind IS NULL AND template_id IS NOT NULL AND template_seq IS NOT NULL
         AND argument='' AND option_id IS NULL AND due_minute IS NULL)),
    ADD CONSTRAINT docs_automation_schedule CHECK (
        (due_minute IS NULL AND eligible_from IS NULL)
        OR (due_minute IS NOT NULL AND due_minute BETWEEN 0 AND 1439
         AND eligible_from IS NOT NULL AND watch_id IS NOT NULL AND watch_kind='date'));

ALTER TABLE docs_automation_runs
    ADD COLUMN created_row_id UUID,
    ADD COLUMN due_on DATE,
    ADD COLUMN row_seq BIGINT,
    ADD FOREIGN KEY(document_id,source_id,created_row_id)
        REFERENCES docs_rows(document_id,source_id,id) ON DELETE SET NULL (created_row_id);

-- 최초 시도에만 날짜별 유일성을 적용한다. 재시도는 같은 사건의 승인 순번을 유지한다.
CREATE UNIQUE INDEX docs_automation_occurrence
    ON docs_automation_runs(document_id,source_id,rule_id,row_id,due_on)
    WHERE due_on IS NOT NULL AND event_seq=attempt_seq;
CREATE INDEX docs_automation_dates ON docs_automations(document_id,source_id,watch_id)
    WHERE due_minute IS NOT NULL AND NOT paused;

-- 입력자 권한을 나중에 재검사한다. 자동 생성한 기본 날짜로 다른 규칙을 호출하지 않는다.
ALTER TABLE docs_property_values
    ADD COLUMN date_actor UUID REFERENCES members(id),
    ADD COLUMN automatic_date BOOLEAN NOT NULL DEFAULT false;

-- 날짜 열의 표준 형식은 YYYY-MM-DD다. 한국 시간 자정 기준으로 지난 회차를 포함한다.
CREATE VIEW docs_automation_due AS
SELECT a.*,r.id AS row_id,r.source_page_id AS page_id,v.date_actor,day.due_date
FROM docs_automations a
JOIN docs_property_values v ON v.document_id=a.document_id AND v.source_id=a.source_id AND v.property_id=a.watch_id
JOIN docs_rows r ON r.document_id=v.document_id AND r.source_id=v.source_id AND r.id=v.row_id
CROSS JOIN LATERAL (SELECT CASE WHEN v.kind='date' THEN (v.value #>> '{}')::date END AS due_date) day
WHERE a.due_minute IS NOT NULL AND NOT a.paused AND v.kind='date' AND NOT v.automatic_date
  AND day.due_date >= a.eligible_from
  AND day.due_date + a.due_minute * interval '1 minute' <= now() AT TIME ZONE 'Asia/Seoul'
  AND NOT EXISTS (SELECT 1 FROM docs_automation_runs h WHERE h.document_id=a.document_id
      AND h.source_id=a.source_id AND h.rule_id=a.id AND h.row_id=r.id
      AND h.event_seq=h.attempt_seq AND h.due_on IS NOT NULL AND h.due_on=day.due_date);
