-- 파일 삭제나 회원 탈퇴 후에도 미처 지우지 못한 객체의 식별자는 남긴다.
-- 임의 경로 대신 일반 파일을 저장할 때 발급한 두 UUID로만 키를 구성한다.
CREATE TABLE drive_revision_cleanup (
    owner_id UUID NOT NULL,
    object_id UUID NOT NULL,
    staged BOOLEAN NOT NULL DEFAULT FALSE,
    due_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (owner_id, object_id)
);
CREATE INDEX drive_revision_cleanup_due ON drive_revision_cleanup(due_at);
CREATE INDEX file_revisions_expiry ON file_revisions(created_at, id);
CREATE INDEX file_revisions_object_key ON file_revisions(object_key);
CREATE INDEX drive_files_current_revision ON drive_files(current_revision_id);
CREATE INDEX drive_files_thumbnail_key ON drive_files(thumbnail_key) WHERE thumbnail_key IS NOT NULL;
