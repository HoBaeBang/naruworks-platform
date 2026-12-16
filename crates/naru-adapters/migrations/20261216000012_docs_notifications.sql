-- 셀 수정·템플릿·알림 중 하나만 선택한다. 담당자 열은 반드시 같은 원본에 속한다.
ALTER TABLE docs_automations
    ADD COLUMN notify TEXT CHECK (notify IN ('creator','assignee')),
    ADD COLUMN assignee_id UUID,
    ADD COLUMN assignee_kind TEXT GENERATED ALWAYS AS ('assignee'::text) STORED,
    DROP CONSTRAINT docs_automation_action,
    DROP CONSTRAINT docs_automation_value,
    ADD CONSTRAINT docs_automation_assignee FOREIGN KEY(document_id,source_id,assignee_id,assignee_kind)
        REFERENCES docs_properties(document_id,source_id,id,kind),
    ADD CONSTRAINT docs_automation_action CHECK (
        num_nonnulls(field_id,template_id,notify)=1
        AND (field_id IS NULL)=(field_kind IS NULL)
        AND (template_id IS NULL)=(template_seq IS NULL)
        AND (field_id IS NULL OR field_id IS DISTINCT FROM watch_id)
        AND (template_id IS NULL OR due_minute IS NULL)
        AND (assignee_id IS NOT NULL)=(notify IS NOT DISTINCT FROM 'assignee')
        AND (assignee_id IS NULL OR watch_id IS NOT NULL)),
    ADD CONSTRAINT docs_automation_value CHECK (
        CASE WHEN field_id IS NULL THEN argument='' AND option_id IS NULL
             WHEN field_kind IN ('status','select') THEN option_id IS NOT NULL AND argument=''
             ELSE field_kind IN ('checkbox','number','text') AND option_id IS NULL AND char_length(argument) BETWEEN 1 AND 2048 END);

-- 승인 이력은 저장점이 끝난 뒤 같은 거래에서 쓴다. 이름, 셀 내용, 표시명은 복사하지 않는다.
CREATE TABLE docs_notifications (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    document_id UUID NOT NULL, source_id UUID NOT NULL, row_id UUID NOT NULL,
    rule_id UUID NOT NULL, event_seq BIGINT NOT NULL, attempt_seq BIGINT NOT NULL,
    recipient_id UUID NOT NULL REFERENCES members(id) ON DELETE CASCADE,
    shared_at TIMESTAMPTZ, watch_id UUID, assignee_id UUID,
    kind TEXT NOT NULL CHECK (kind IN ('rowAdded','valueChanged','dateReached')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(), read_at TIMESTAMPTZ,
    UNIQUE(document_id,source_id,rule_id,event_seq,recipient_id),
    FOREIGN KEY(document_id,source_id,rule_id,attempt_seq)
        REFERENCES docs_automation_runs(document_id,source_id,rule_id,attempt_seq)
        ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY(document_id,source_id,row_id) REFERENCES docs_rows(document_id,source_id,id) ON DELETE CASCADE,
    FOREIGN KEY(document_id,watch_id) REFERENCES docs_properties(document_id,id) ON DELETE CASCADE,
    FOREIGN KEY(document_id,row_id,assignee_id) REFERENCES docs_assignees(document_id,row_id,property_id) ON DELETE CASCADE
);
CREATE INDEX docs_notifications_member ON docs_notifications(document_id,recipient_id,created_at DESC,id);

-- 전달, 목록·미확인 수, 읽음 처리에서 같은 조건을 사용한다.
CREATE FUNCTION docs_can_receive(doc uuid, src uuid, rid uuid, person uuid, watched uuid, assigned uuid)
RETURNS boolean LANGUAGE sql STABLE AS $$
WITH RECURSIVE path(id,parent_id,state) AS (
    SELECT p.id,p.parent_id,p.state FROM docs_rows r JOIN docs_pages p ON p.document_id=r.document_id AND p.id=r.page_id
    WHERE r.document_id=doc AND r.source_id=src AND r.id=rid
    UNION
    SELECT p.id,p.parent_id,p.state FROM path a JOIN docs_pages p ON p.id=a.parent_id AND p.document_id=doc
)
SELECT EXISTS(SELECT 1 FROM path)
    AND NOT EXISTS (SELECT 1 FROM path WHERE state<>'active')
    AND NOT EXISTS (SELECT 1 FROM docs_row_limits l JOIN docs_rows r ON r.document_id=l.document_id AND r.id=l.row_id
        JOIN path a ON r.page_id=a.id WHERE l.document_id=doc AND l.member_id=person AND l.mode='hidden')
    AND NOT EXISTS (SELECT 1 FROM docs_column_limits c WHERE c.document_id=doc AND c.source_id=src
        AND c.property_id IN (watched,assigned) AND c.member_id=person AND c.mode='hidden')
    AND (assigned IS NULL OR EXISTS (SELECT 1 FROM docs_assignees x WHERE x.document_id=doc AND x.source_id=src
        AND x.row_id=rid AND x.property_id=assigned AND x.member_id=person))
$$;

CREATE VIEW docs_visible_notifications AS
SELECT n.id,n.document_id,n.recipient_id,n.created_at,n.read_at,n.kind,r.page_id
FROM docs_notifications n JOIN docs_rows r ON r.document_id=n.document_id AND r.id=n.row_id
JOIN docs_documents d ON d.id=n.document_id
JOIN drive_items i ON i.id=d.file_id
JOIN members m ON m.id=n.recipient_id AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
JOIN members o ON o.id=i.owner_id AND NOT o.suspended AND o.withdrawn_at IS NULL AND o.purged_at IS NULL
LEFT JOIN member_file_shares s ON s.file_id=i.id AND s.grantee_member_id=n.recipient_id
WHERE (i.owner_id=n.recipient_id OR (s.created_at=n.shared_at AND (s.role='edit' OR s.download_allowed)))
    AND docs_can_receive(n.document_id,n.source_id,n.row_id,n.recipient_id,n.watch_id,n.assignee_id);

-- 담당자가 바뀌면 이후 같은 회원을 다시 지정해도 이전 담당 알림이 되살아나지 않는다.
CREATE FUNCTION docs_clear_assignee_notices() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM docs_notifications WHERE document_id=OLD.document_id AND row_id=OLD.row_id
        AND assignee_id=OLD.property_id AND recipient_id=OLD.member_id;
    RETURN NEW;
END
$$;
CREATE TRIGGER docs_changed_assignee AFTER UPDATE OF member_id ON docs_assignees
    FOR EACH ROW WHEN (OLD.member_id IS DISTINCT FROM NEW.member_id)
    EXECUTE FUNCTION docs_clear_assignee_notices();
