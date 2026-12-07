-- NaruWorks 1차 출시(MVP) 초기 스키마 (03-ARCHITECTURE.md §5 기준)

-- 1. 회원 및 계정 설정
CREATE TABLE members (
    id              UUID PRIMARY KEY,
    google_subject  TEXT NOT NULL UNIQUE CHECK (length(trim(google_subject)) > 0),
    google_name     TEXT NOT NULL,
    google_email    TEXT NOT NULL CHECK (length(trim(google_email)) > 0),
    photo_url       TEXT,
    suspended       BOOLEAN NOT NULL DEFAULT FALSE,
    withdrawn_at    TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX members_active_email_idx
    ON members (lower(google_email))
    WHERE withdrawn_at IS NULL AND suspended = FALSE;

CREATE INDEX members_withdrawn_at_idx
    ON members (withdrawn_at)
    WHERE withdrawn_at IS NOT NULL;

CREATE TABLE member_settings (
    member_id    UUID PRIMARY KEY REFERENCES members(id) ON DELETE CASCADE,
    display_name TEXT UNIQUE CHECK (display_name IS NULL OR length(trim(display_name)) > 0),
    language     TEXT CHECK (language IS NULL OR language IN ('ko', 'en')),
    theme        TEXT NOT NULL DEFAULT 'system' CHECK (theme IN ('system', 'light', 'dark')),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- 2. 나루 로그인 세션
CREATE TABLE sessions (
    id                UUID PRIMARY KEY,
    member_id         UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    credential_digest BYTEA NOT NULL UNIQUE CHECK (octet_length(credential_digest) = 32),
    login_started_at  TIMESTAMPTZ NOT NULL,
    last_activity_at  TIMESTAMPTZ NOT NULL CHECK (last_activity_at >= login_started_at),
    data_restored     BOOLEAN NOT NULL DEFAULT FALSE,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX sessions_member_id_idx ON sessions (member_id);

-- 3. 자체 OIDC Provider (SSO B-1: Litpage 연동)
CREATE TABLE oidc_clients (
    client_id                  TEXT PRIMARY KEY CHECK (length(trim(client_id)) > 0),
    redirect_uri               TEXT NOT NULL CHECK (redirect_uri LIKE 'https://%'),
    post_logout_redirect_uri   TEXT NOT NULL CHECK (post_logout_redirect_uri LIKE 'https://%'),
    backchannel_logout_uri     TEXT NOT NULL CHECK (backchannel_logout_uri LIKE 'https://%'),
    grant_types                TEXT[] NOT NULL CHECK (grant_types = ARRAY['authorization_code', 'refresh_token']),
    token_endpoint_auth_method TEXT NOT NULL CHECK (token_endpoint_auth_method = 'client_secret_basic'),
    client_secret_ref          TEXT NOT NULL CHECK (length(trim(client_secret_ref)) > 0),
    UNIQUE (client_id, redirect_uri)
);

CREATE TABLE oidc_authorization_codes (
    code_digest    BYTEA PRIMARY KEY CHECK (octet_length(code_digest) = 32),
    client_id      TEXT NOT NULL,
    redirect_uri   TEXT NOT NULL,
    session_id     UUID NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    pkce_challenge TEXT NOT NULL CHECK (length(pkce_challenge) = 43),
    pkce_method    TEXT NOT NULL CHECK (pkce_method = 'S256'),
    nonce          TEXT NOT NULL CHECK (length(trim(nonce)) > 0),
    issued_at      TIMESTAMPTZ NOT NULL,
    expires_at     TIMESTAMPTZ NOT NULL CHECK (expires_at > issued_at),
    consumed_at    TIMESTAMPTZ CHECK (consumed_at IS NULL OR (consumed_at >= issued_at AND consumed_at < expires_at)),
    FOREIGN KEY (client_id, redirect_uri) REFERENCES oidc_clients(client_id, redirect_uri) ON DELETE CASCADE
);

CREATE INDEX oidc_auth_codes_session_idx ON oidc_authorization_codes (session_id);
CREATE INDEX oidc_auth_codes_expiry_idx ON oidc_authorization_codes (expires_at);

CREATE TABLE oidc_signing_keys (
    kid            TEXT PRIMARY KEY CHECK (length(trim(kid)) > 0),
    algorithm      TEXT NOT NULL CHECK (algorithm = 'RS256'),
    activated_at   TIMESTAMPTZ,
    deactivated_at TIMESTAMPTZ CHECK (deactivated_at IS NULL OR (activated_at IS NOT NULL AND deactivated_at >= activated_at)),
    key_ref        TEXT NOT NULL CHECK (length(trim(key_ref)) > 0)
);

CREATE UNIQUE INDEX oidc_signing_keys_one_active_idx
    ON oidc_signing_keys (algorithm)
    WHERE activated_at IS NOT NULL AND deactivated_at IS NULL;

CREATE TABLE oidc_token_grants (
    refresh_token_digest BYTEA PRIMARY KEY CHECK (octet_length(refresh_token_digest) = 32),
    access_token_digest  BYTEA NOT NULL UNIQUE CHECK (octet_length(access_token_digest) = 32),
    family_id            UUID NOT NULL,
    client_id            TEXT NOT NULL REFERENCES oidc_clients(client_id) ON DELETE CASCADE,
    session_id           UUID NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    issued_at            TIMESTAMPTZ NOT NULL,
    access_expires_at    TIMESTAMPTZ NOT NULL CHECK (access_expires_at > issued_at),
    refresh_expires_at   TIMESTAMPTZ NOT NULL CHECK (refresh_expires_at >= access_expires_at),
    refresh_used_at      TIMESTAMPTZ CHECK (refresh_used_at IS NULL OR (refresh_used_at >= issued_at AND refresh_used_at < refresh_expires_at)),
    revoked_at           TIMESTAMPTZ CHECK (revoked_at IS NULL OR revoked_at >= issued_at)
);

CREATE INDEX oidc_token_grants_session_idx ON oidc_token_grants (session_id);
CREATE INDEX oidc_token_grants_family_idx ON oidc_token_grants (client_id, session_id, family_id);

CREATE TABLE oidc_logout_deliveries (
    id              UUID PRIMARY KEY,
    client_id       TEXT NOT NULL REFERENCES oidc_clients(client_id) ON DELETE RESTRICT,
    sid             UUID NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    next_attempt_at TIMESTAMPTZ NOT NULL CHECK (next_attempt_at >= created_at),
    delivered_at    TIMESTAMPTZ CHECK (delivered_at IS NULL OR delivered_at >= created_at),
    UNIQUE (client_id, sid)
);

CREATE INDEX oidc_logout_deliveries_pending_idx
    ON oidc_logout_deliveries (next_attempt_at)
    WHERE delivered_at IS NULL;

-- 4. 서비스 카탈로그 및 카테고리
CREATE TABLE categories (
    id         UUID PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE CHECK (length(trim(name)) BETWEEN 1 AND 50),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE services (
    id          UUID PRIMARY KEY,
    slug        TEXT NOT NULL UNIQUE CHECK (length(trim(slug)) > 0),
    name        TEXT NOT NULL CHECK (length(trim(name)) > 0),
    category_id UUID NOT NULL REFERENCES categories(id) ON DELETE RESTRICT,
    kind        TEXT NOT NULL CHECK (kind IN ('native', 'oss')),
    visible     BOOLEAN NOT NULL DEFAULT TRUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX services_category_idx ON services (category_id);

-- 5. 나루 드라이브 · 버전 · Litpage 저장 폴더
CREATE TABLE drive_items (
    id                 UUID PRIMARY KEY,
    owner_id           UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    parent_id          UUID REFERENCES drive_items(id) ON DELETE CASCADE,
    kind               TEXT NOT NULL CHECK (kind IN ('folder', 'file')),
    name               TEXT NOT NULL CHECK (length(trim(name)) > 0),
    trashed_at         TIMESTAMPTZ,
    original_parent_id UUID,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX drive_items_owner_parent_idx
    ON drive_items (owner_id, parent_id)
    WHERE trashed_at IS NULL;

CREATE INDEX drive_items_trashed_idx
    ON drive_items (owner_id, trashed_at)
    WHERE trashed_at IS NOT NULL;

CREATE UNIQUE INDEX drive_items_unique_active_root_name_idx
    ON drive_items (owner_id, name)
    WHERE parent_id IS NULL AND trashed_at IS NULL;

CREATE UNIQUE INDEX drive_items_unique_active_child_name_idx
    ON drive_items (owner_id, parent_id, name)
    WHERE parent_id IS NOT NULL AND trashed_at IS NULL;

CREATE TABLE drive_files (
    item_id             UUID PRIMARY KEY REFERENCES drive_items(id) ON DELETE CASCADE,
    current_revision_id UUID,
    mime_type           TEXT NOT NULL,
    is_litpage_doc      BOOLEAN NOT NULL DEFAULT FALSE,
    thumbnail_status    TEXT NOT NULL DEFAULT 'pending' CHECK (thumbnail_status IN ('pending', 'ready', 'unsupported', 'failed')),
    thumbnail_key       TEXT
);

CREATE TABLE file_revisions (
    id          UUID PRIMARY KEY,
    file_id     UUID NOT NULL REFERENCES drive_files(item_id) ON DELETE CASCADE,
    revision_no INTEGER NOT NULL CHECK (revision_no >= 1),
    object_key  TEXT NOT NULL CHECK (length(trim(object_key)) > 0),
    size_bytes  BIGINT NOT NULL CHECK (size_bytes BETWEEN 1 AND 1073741824),
    sha256      TEXT NOT NULL CHECK (length(sha256) = 64),
    created_by  UUID REFERENCES members(id) ON DELETE SET NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (file_id, revision_no)
);

ALTER TABLE drive_files
    ADD CONSTRAINT drive_files_current_revision_fk
    FOREIGN KEY (current_revision_id) REFERENCES file_revisions(id) ON DELETE SET NULL;

CREATE TABLE litpage_storage_folders (
    member_id      UUID PRIMARY KEY REFERENCES members(id) ON DELETE CASCADE,
    folder_item_id UUID NOT NULL REFERENCES drive_items(id) ON DELETE RESTRICT,
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- 6. 회원 공유 및 비회원 공개 링크
CREATE TABLE member_file_shares (
    file_id           UUID NOT NULL REFERENCES drive_files(item_id) ON DELETE CASCADE,
    grantee_member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    role              TEXT NOT NULL CHECK (role IN ('view', 'edit')),
    download_allowed  BOOLEAN NOT NULL DEFAULT TRUE,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (file_id, grantee_member_id)
);

CREATE INDEX member_file_shares_grantee_idx ON member_file_shares (grantee_member_id);

CREATE TABLE public_file_links (
    file_id          UUID PRIMARY KEY REFERENCES drive_files(item_id) ON DELETE CASCADE,
    link_key_digest  BYTEA NOT NULL UNIQUE CHECK (octet_length(link_key_digest) = 32),
    enabled          BOOLEAN NOT NULL DEFAULT TRUE,
    download_allowed BOOLEAN NOT NULL DEFAULT FALSE,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- 7. 관리자 감사 기록 · 삭제 원장 · 백그라운드 잡 큐
CREATE TABLE admin_audit_logs (
    id          BIGSERIAL PRIMARY KEY,
    actor_id    UUID NOT NULL REFERENCES members(id) ON DELETE RESTRICT,
    action      TEXT NOT NULL CHECK (action IN ('member_suspend', 'member_unsuspend', 'oss_hide', 'oss_show')),
    target_type TEXT NOT NULL CHECK (target_type IN ('member', 'service')),
    target_id   UUID NOT NULL,
    request_id  TEXT NOT NULL,
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX admin_audit_logs_occurred_idx ON admin_audit_logs (occurred_at DESC);

CREATE TABLE deletion_events (
    id          BIGSERIAL PRIMARY KEY,
    target_id   UUID NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('member_purged', 'drive_item_purged')),
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX deletion_events_occurred_idx ON deletion_events (occurred_at DESC);

CREATE TABLE background_jobs (
    id           UUID PRIMARY KEY,
    job_type     TEXT NOT NULL,
    payload      JSONB NOT NULL DEFAULT '{}'::jsonb,
    status       TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'running', 'done', 'failed')),
    attempts     INTEGER NOT NULL DEFAULT 0,
    run_after    TIMESTAMPTZ NOT NULL DEFAULT now(),
    locked_at    TIMESTAMPTZ,
    last_error   TEXT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX background_jobs_runnable_idx
    ON background_jobs (run_after)
    WHERE status = 'pending';

-- 8. 초기 시드 데이터 (01-SPEC.md §2.2: 문서=Litpage, 저장소=나루 드라이브)
INSERT INTO categories (id, name, sort_order) VALUES
    ('00000000-0000-4000-8000-000000000001', '문서', 1),
    ('00000000-0000-4000-8000-000000000002', '저장소', 2)
ON CONFLICT (name) DO NOTHING;

INSERT INTO services (id, slug, name, category_id, kind, visible) VALUES
    ('00000000-0000-4000-8000-000000000101', 'litpage', 'Litpage', '00000000-0000-4000-8000-000000000001', 'oss', TRUE),
    ('00000000-0000-4000-8000-000000000102', 'drive', '나루 드라이브', '00000000-0000-4000-8000-000000000002', 'native', TRUE)
ON CONFLICT (slug) DO NOTHING;
