-- 기존 오픈소스 기록을 보존하며 내장 서비스 변경을 구분한다.
ALTER TABLE admin_audit_logs DROP CONSTRAINT admin_audit_logs_action_check;
ALTER TABLE admin_audit_logs ADD CONSTRAINT admin_audit_logs_action_check
    CHECK (action IN ('member_suspend', 'member_unsuspend', 'oss_hide', 'oss_show', 'service_hide', 'service_show'));
