-- DEC-122 Cloudflare 본문 한도 예외용 내부 분할 업로드 세션 테이블

CREATE TABLE upload_sessions (
    id                  UUID PRIMARY KEY,
    owner_id            UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    parent_id           UUID REFERENCES drive_items(id) ON DELETE SET NULL,
    desired_name        TEXT NOT NULL CHECK (length(trim(desired_name)) > 0),
    mime_type           TEXT NOT NULL,
    expected_size_bytes BIGINT CHECK (expected_size_bytes IS NULL OR expected_size_bytes BETWEEN 1 AND 1073741824),
    status              TEXT NOT NULL DEFAULT 'in_progress' CHECK (status IN ('in_progress', 'completed', 'aborted')),
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX upload_sessions_owner_status_idx ON upload_sessions (owner_id, status);

CREATE TABLE upload_parts (
    upload_id   UUID NOT NULL REFERENCES upload_sessions(id) ON DELETE CASCADE,
    part_number INTEGER NOT NULL CHECK (part_number BETWEEN 1 AND 10000),
    size_bytes  BIGINT NOT NULL CHECK (size_bytes > 0),
    sha256      TEXT NOT NULL CHECK (length(sha256) = 64),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (upload_id, part_number)
);
