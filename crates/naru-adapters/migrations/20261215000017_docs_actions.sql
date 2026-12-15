ALTER TABLE docs_properties DROP CONSTRAINT docs_property_shape,
    ADD CONSTRAINT docs_property_shape CHECK (
        (kind='title' AND name IS NULL) OR
        (kind IN ('text','number','checkbox','select','multiSelect','status',
                  'date','dateRange','url','email','phone','assignee','file','relation','formula','rollup','button','verification','location','place',
                  'autoNumber','createdBy','createdAt','editedBy','editedAt') AND name IS NOT NULL AND
         char_length(btrim(name)) BETWEEN 1 AND 80 AND name !~ '[[:cntrl:]]')
    );

-- 검증 대상과 행은 반드시 같은 원본이다. 날짜의 종료 경계는 한국 표준시로 읽는다.
CREATE TABLE docs_verifications (
    document_id UUID NOT NULL, source_id UUID NOT NULL, property_id UUID NOT NULL,
    kind TEXT NOT NULL DEFAULT 'verification' CHECK (kind='verification'),
    row_id UUID NOT NULL, approved_seq BIGINT NOT NULL, expires_on DATE NOT NULL,
    cancelled BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY(document_id,property_id,row_id),
    FOREIGN KEY(document_id,approved_seq) REFERENCES docs_changes(document_id,seq) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(document_id,source_id,property_id,kind)
        REFERENCES docs_properties(document_id,source_id,id,kind) ON DELETE CASCADE,
    FOREIGN KEY(document_id,source_id,row_id)
        REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE
);

-- 버튼 정의는 한 단계만 허용한다. 제목은 새 행, 다른 유형은 현재 행 한 칸을 바꾼다.
CREATE TABLE docs_buttons (
    document_id UUID NOT NULL, source_id UUID NOT NULL, property_id UUID NOT NULL,
    kind TEXT NOT NULL DEFAULT 'button' CHECK (kind='button'),
    field_id UUID NOT NULL, field_kind TEXT NOT NULL,
    argument TEXT NOT NULL, option_id UUID, paused BOOLEAN NOT NULL, defined_seq BIGINT NOT NULL,
    PRIMARY KEY(document_id,property_id),
    UNIQUE(document_id,source_id,property_id),
    FOREIGN KEY(document_id,defined_seq) REFERENCES docs_changes(document_id,seq) DEFERRABLE INITIALLY DEFERRED,
    CHECK ((field_kind IN ('status','select') AND option_id IS NOT NULL AND argument='')
        OR (field_kind IN ('title','checkbox','number','text') AND option_id IS NULL
            AND char_length(argument) BETWEEN 1 AND 2048)),
    FOREIGN KEY(document_id,source_id,property_id,kind)
        REFERENCES docs_properties(document_id,source_id,id,kind) ON DELETE CASCADE,
    CONSTRAINT docs_button_field FOREIGN KEY(document_id,source_id,field_id,field_kind)
        REFERENCES docs_properties(document_id,source_id,id,kind),
    CONSTRAINT docs_button_option FOREIGN KEY(document_id,source_id,field_id,field_kind,option_id)
        REFERENCES docs_property_options(document_id,source_id,property_id,kind,id)
);

-- 승인된 실행만 기록한다. 실행 키와 실행 주체는 같은 트랜잭션의 docs_changes에서 찾는다.
CREATE TABLE docs_button_runs (
    document_id UUID NOT NULL, source_id UUID NOT NULL, property_id UUID NOT NULL,
    row_id UUID NOT NULL, approved_seq BIGINT NOT NULL,
    field_id UUID NOT NULL, created_row_id UUID,
    PRIMARY KEY(document_id,approved_seq),
    FOREIGN KEY(document_id,approved_seq) REFERENCES docs_changes(document_id,seq) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(document_id,source_id,property_id)
        REFERENCES docs_buttons(document_id,source_id,property_id) ON DELETE CASCADE,
    FOREIGN KEY(document_id,source_id,row_id)
        REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY(document_id,source_id,created_row_id)
        REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_button_runs_row ON docs_button_runs(document_id,row_id,property_id,approved_seq DESC);
