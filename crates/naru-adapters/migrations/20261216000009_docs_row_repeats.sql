-- 실행 승인은 사본과 복원 패키지에 전달하지 않는다.
CREATE TABLE docs_row_repeats (
    document_id UUID NOT NULL,
    source_id UUID NOT NULL,
    template_id UUID NOT NULL,
    template_seq BIGINT NOT NULL,
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    frequency TEXT NOT NULL,
    day INTEGER NOT NULL,
    minute INTEGER NOT NULL CHECK (minute BETWEEN 0 AND 1439),
    state TEXT NOT NULL DEFAULT 'active',
    next_at TIMESTAMPTZ,
    last_at TIMESTAMPTZ,
    failure TEXT CHECK (failure IN ('access','save')),
    PRIMARY KEY (document_id,source_id,template_id),
    FOREIGN KEY (document_id,source_id,template_id)
        REFERENCES docs_row_templates(document_id,source_id,id) ON DELETE CASCADE,
    CHECK ((frequency='daily' AND day=0)
        OR (frequency='weekly' AND day BETWEEN 1 AND 7)
        OR (frequency='monthly' AND day BETWEEN 1 AND 31)),
    CHECK ((state='active' AND next_at IS NOT NULL AND failure IS NULL)
        OR (state='paused' AND next_at IS NULL AND failure IS NULL)
        OR (state='failed' AND next_at IS NOT NULL AND failure IS NOT NULL))
);
CREATE INDEX docs_row_repeats_due ON docs_row_repeats(next_at,document_id) WHERE state='active';
