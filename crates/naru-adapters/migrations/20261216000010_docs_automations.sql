-- 조건 열이 없으면 행 추가, 있으면 해당 셀의 실제 값 변경에만 반응한다.
CREATE TABLE docs_automations (
    document_id UUID NOT NULL, source_id UUID NOT NULL, id UUID DEFAULT gen_random_uuid(),
    member_id UUID NOT NULL REFERENCES members(id), defined_seq BIGINT NOT NULL,
    name TEXT NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 80),
    watch_id UUID, watch_kind TEXT, field_id UUID NOT NULL, field_kind TEXT NOT NULL,
    argument TEXT NOT NULL, option_id UUID, paused BOOLEAN NOT NULL DEFAULT false,
    PRIMARY KEY(document_id,source_id,id),
    CHECK ((watch_id IS NULL) = (watch_kind IS NULL)),
    CHECK (watch_id IS DISTINCT FROM field_id),
    CHECK ((field_kind IN ('status','select') AND option_id IS NOT NULL AND argument='')
        OR (field_kind IN ('checkbox','number','text') AND option_id IS NULL
            AND char_length(argument) BETWEEN 1 AND 2048)),
    FOREIGN KEY(document_id,defined_seq) REFERENCES docs_changes(document_id,seq) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(document_id,source_id) REFERENCES docs_databases(document_id,id) ON DELETE CASCADE,
    CONSTRAINT docs_automation_watch FOREIGN KEY(document_id,source_id,watch_id,watch_kind)
        REFERENCES docs_properties(document_id,source_id,id,kind),
    CONSTRAINT docs_automation_field FOREIGN KEY(document_id,source_id,field_id,field_kind)
        REFERENCES docs_properties(document_id,source_id,id,kind),
    CONSTRAINT docs_automation_option FOREIGN KEY(document_id,source_id,field_id,field_kind,option_id)
        REFERENCES docs_property_options(document_id,source_id,property_id,kind,id)
);

-- 실행마다 입력값은 남기지 않는다. 원래 승인과 재시도 승인을 구분하고 한 사건당 한 번만 성공한다.
CREATE TABLE docs_automation_runs (
    document_id UUID NOT NULL, source_id UUID NOT NULL, rule_id UUID NOT NULL,
    row_id UUID NOT NULL, event_seq BIGINT NOT NULL, attempt_seq BIGINT NOT NULL,
    event_actor UUID REFERENCES members(id), defined_seq BIGINT NOT NULL,
    superseded BOOLEAN NOT NULL DEFAULT false,
    failure TEXT CHECK (failure IN ('access','save')),
    PRIMARY KEY(document_id,source_id,rule_id,attempt_seq),
    CHECK (attempt_seq >= event_seq AND event_seq > defined_seq),
    FOREIGN KEY(document_id,source_id,rule_id) REFERENCES docs_automations(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY(document_id,source_id,row_id) REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY(document_id,event_seq) REFERENCES docs_changes(document_id,seq) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(document_id,attempt_seq) REFERENCES docs_changes(document_id,seq) DEFERRABLE INITIALLY DEFERRED
);
CREATE INDEX docs_automation_failures ON docs_automation_runs(document_id,source_id,event_seq) WHERE failure IS NOT NULL;
CREATE UNIQUE INDEX docs_automation_success ON docs_automation_runs(document_id,source_id,rule_id,event_seq) WHERE failure IS NULL;
CREATE INDEX docs_rows_automation ON docs_rows(document_id,source_id,edited_seq);
