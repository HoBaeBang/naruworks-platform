-- 본인의 페이지당 설정 한 건이 도래하면 같은 버전이 곧 알림이다. 취소 상태도 버전을 유지한다.
CREATE TABLE docs_page_reminders (
    document_id UUID NOT NULL REFERENCES docs_documents(id) ON DELETE CASCADE,
    page_id UUID,
    member_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    version UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    due_at TIMESTAMPTZ,
    time_zone TEXT,
    read_at TIMESTAMPTZ,
    paused BOOLEAN NOT NULL DEFAULT FALSE,
    CHECK ((due_at IS NULL) = (time_zone IS NULL)),
    CHECK (due_at IS NOT NULL OR (read_at IS NULL AND NOT paused)),
    UNIQUE NULLS NOT DISTINCT (document_id,page_id,member_id),
    FOREIGN KEY(document_id,page_id) REFERENCES docs_pages(document_id,id) ON DELETE CASCADE
);
CREATE INDEX docs_personal_reminders ON docs_page_reminders(member_id,document_id) WHERE due_at IS NOT NULL;

-- 기존 문서·드라이브 검사와 같은 열람 조건이다. 드라이브 휴지통은 상위 폴더도 확인한다.
CREATE FUNCTION docs_reminder_visible(doc uuid,page uuid,person uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
SELECT EXISTS(
    SELECT 1 FROM docs_documents d
    JOIN drive_items i ON i.id=d.file_id
    JOIN members m ON m.id=person AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
    JOIN members o ON o.id=i.owner_id AND NOT o.suspended AND o.withdrawn_at IS NULL AND o.purged_at IS NULL
    JOIN services svc ON svc.slug='naru-docs' AND svc.kind='native' AND svc.visible
    WHERE d.id=doc AND (i.owner_id=person OR EXISTS(
        SELECT 1 FROM member_file_shares s WHERE s.file_id=i.id AND s.grantee_member_id=person
            AND (s.role='edit' OR s.download_allowed)))
    AND docs_comment_page_visible(doc,page,person)
    AND NOT EXISTS (
        WITH RECURSIVE path(id,parent_id,trashed_at) AS (
            SELECT i.id,i.parent_id,i.trashed_at
            UNION
            SELECT p.id,p.parent_id,p.trashed_at FROM drive_items p JOIN path c ON p.id=c.parent_id
        )
        SELECT 1 FROM path WHERE trashed_at IS NOT NULL
    )
);
$$;

ALTER VIEW docs_inbox RENAME TO docs_inbox_without_reminders;
CREATE VIEW docs_inbox AS
SELECT *,NULL::text AS time_zone FROM docs_inbox_without_reminders
UNION ALL
SELECT version,document_id,member_id,due_at,read_at,'reminder',page_id,NULL::uuid,NULL::uuid,time_zone
FROM docs_page_reminders
WHERE NOT paused AND due_at<=statement_timestamp() AND docs_reminder_visible(document_id,page_id,member_id);

-- 공유 회수는 예약과 도래분 모두 폐기한다. 재공유 직후에도 지난 버전으로 다시 설정할 수 없다.
CREATE FUNCTION docs_revoke_reminders() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' OR NOT (NEW.role='edit' OR NEW.download_allowed) OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        DELETE FROM docs_page_reminders WHERE member_id=OLD.grantee_member_id
            AND document_id=(SELECT id FROM docs_documents WHERE file_id=OLD.file_id);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_revoke_reminders AFTER UPDATE OR DELETE ON member_file_shares
    FOR EACH ROW EXECUTE FUNCTION docs_revoke_reminders();

-- 일시적으로 못 읽는 동안에도 도래 시점이 지나기 전에 복구하면 예약을 유지한다.
-- 복구 시점에 이미 지난 예약은 알림으로 노출하지 않고 미설정 상태로 바꾼다.
CREATE FUNCTION docs_check_reminders() RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
    docs UUID[];
    person UUID;
BEGIN
    IF TG_TABLE_NAME='docs_pages' THEN
        docs:=ARRAY[NEW.document_id];
    ELSIF TG_TABLE_NAME='docs_row_limits' THEN
        docs:=ARRAY[COALESCE(NEW.document_id,OLD.document_id)];
        person:=COALESCE(NEW.member_id,OLD.member_id);
    ELSIF TG_TABLE_NAME='drive_items' THEN
        WITH RECURSIVE subtree(id) AS (
            SELECT NEW.id UNION SELECT i.id FROM drive_items i JOIN subtree t ON i.parent_id=t.id
        )
        SELECT ARRAY(SELECT id FROM docs_documents WHERE file_id IN (SELECT id FROM subtree)) INTO docs;
    ELSIF TG_TABLE_NAME='members' THEN
        person:=NEW.id;
        -- 감사 기록 때문에 회원 행이 남아도 개인 시각과 시간대는 보존하지 않는다.
        IF NEW.purged_at IS NOT NULL THEN
            DELETE FROM docs_page_reminders WHERE member_id=person;
        END IF;
        SELECT ARRAY(SELECT d.id FROM docs_documents d JOIN drive_items i ON i.id=d.file_id WHERE i.owner_id=person) INTO docs;
    END IF;
    WITH changed AS MATERIALIZED (
        SELECT version,docs_reminder_visible(document_id,page_id,member_id) AS visible,
            due_at<=statement_timestamp() AS expired
        FROM docs_page_reminders
        WHERE (paused OR due_at>statement_timestamp()) AND (
            CASE WHEN TG_TABLE_NAME='members' THEN member_id=person OR document_id=ANY(docs)
            ELSE (docs IS NULL OR document_id=ANY(docs)) AND (person IS NULL OR member_id=person) END)
        ORDER BY version FOR UPDATE
    )
    UPDATE docs_page_reminders r SET paused=NOT c.visible,
        due_at=CASE WHEN NOT c.expired THEN r.due_at END,
        time_zone=CASE WHEN NOT c.expired THEN r.time_zone END,
        version=CASE WHEN c.expired THEN gen_random_uuid() ELSE r.version END
    FROM changed c WHERE r.version=c.version AND r.paused=c.visible;
    RETURN NULL;
END $$;
CREATE TRIGGER docs_page_reminder_access AFTER UPDATE OF state,parent_id ON docs_pages
    FOR EACH ROW WHEN (OLD.state IS DISTINCT FROM NEW.state OR OLD.parent_id IS DISTINCT FROM NEW.parent_id)
    EXECUTE FUNCTION docs_check_reminders();
CREATE TRIGGER docs_row_reminder_access AFTER INSERT OR UPDATE OR DELETE ON docs_row_limits
    FOR EACH ROW EXECUTE FUNCTION docs_check_reminders();
CREATE TRIGGER docs_drive_reminder_access AFTER UPDATE OF trashed_at,parent_id ON drive_items
    FOR EACH ROW WHEN (OLD.trashed_at IS DISTINCT FROM NEW.trashed_at OR OLD.parent_id IS DISTINCT FROM NEW.parent_id)
    EXECUTE FUNCTION docs_check_reminders();
CREATE TRIGGER docs_member_reminder_access AFTER UPDATE OF suspended,withdrawn_at,purged_at ON members
    FOR EACH ROW WHEN (OLD.suspended IS DISTINCT FROM NEW.suspended OR OLD.withdrawn_at IS DISTINCT FROM NEW.withdrawn_at OR OLD.purged_at IS DISTINCT FROM NEW.purged_at)
    EXECUTE FUNCTION docs_check_reminders();
CREATE TRIGGER docs_service_reminder_access AFTER UPDATE OF visible,kind ON services
    FOR EACH ROW WHEN (NEW.slug='naru-docs' AND (NEW.visible IS DISTINCT FROM OLD.visible OR NEW.kind IS DISTINCT FROM OLD.kind))
    EXECUTE FUNCTION docs_check_reminders();
