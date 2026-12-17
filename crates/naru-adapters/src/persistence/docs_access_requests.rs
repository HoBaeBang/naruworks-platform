use super::*;
use naru_core::domain::sharing::{MemberGrant, ReviewAccess, ShareRole};

fn stale() -> DomainError {
    DomainError::Conflict {
        code: "ACCESS_REQUEST_CHANGED",
        message: "권한 요청을 다시 확인하세요.".into(),
    }
}

async fn current(
    tx: &mut Transaction<'_, Postgres>,
    file: Uuid,
    member: Uuid,
) -> Result<Option<MemberGrant>, DomainError> {
    let row = sqlx::query(
        "SELECT role, download_allowed,comment_allowed,suggestion_allowed FROM member_file_shares
        WHERE file_id=$1 AND grantee_member_id=$2 FOR UPDATE",
    )
    .bind(file)
    .bind(member)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    row.map(|r| {
        Ok(MemberGrant {
            role: ShareRole::parse(r.get("role"))?,
            download_allowed: r.get("download_allowed"),
            review: ReviewAccess {
                comment: r.get("comment_allowed"),
                suggestion: r.get("suggestion_allowed"),
            },
        })
    })
    .transpose()
}

impl PgDocsRepository {
    // 존재하지 않는 주소에서도 세션과 서비스 상태를 동일하게 검증한다.
    async fn applicant_session(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        a: DocumentAccess,
    ) -> Result<(), DomainError> {
        let row = sqlx::query(
            "SELECT s.login_started_at,s.last_activity_at FROM sessions s
            JOIN members m ON m.id=s.member_id AND NOT m.suspended AND m.withdrawn_at IS NULL
            JOIN services svc ON svc.slug='naru-docs' AND svc.kind='native' AND svc.visible
            WHERE s.id=$1 AND s.member_id=$2 FOR SHARE OF s,m,svc",
        )
        .bind(a.session_id)
        .bind(a.member_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(unavailable)?;
        if is_session_expired(
            row.get("login_started_at"),
            row.get("last_activity_at"),
            self.clock.now(),
        ) {
            return Err(unavailable());
        }
        Ok(())
    }

    pub(super) async fn do_applicant_request(
        &self,
        a: DocumentAccess,
        action: ApplicantAction,
    ) -> Result<Option<RequestStatus>, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        self.applicant_session(&mut tx, a).await?;
        match action {
            ApplicantAction::Read => {}
            ApplicantAction::Cancel(id) => {
                let deleted = sqlx::query(
                    "DELETE FROM docs_access_requests
                     WHERE requester=$1 AND address_id=$2 AND id=$3 AND state='pending'",
                )
                .bind(a.member_id)
                .bind(a.document_id)
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
                if deleted.rows_affected() == 0 {
                    return Err(stale());
                }
            }
            ApplicantAction::Submit(kind, previous) => {
                // 주소가 다른 동시 신청도 한도 판정까지 한 신청자씩 처리한다.
                sqlx::query(
                    "SELECT pg_advisory_xact_lock(
                        hashtextextended('docs-request:' || $1::uuid::text,0))",
                )
                .bind(a.member_id)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
                // 같은 요청의 재전송은 기존 결과를 읽는다. 거절을 본 뒤 다시 보낼 때만 교체한다.
                sqlx::query(
                    "DELETE FROM docs_access_requests
                     WHERE requester=$1 AND requested_at<=now()-interval '7 days'",
                )
                .bind(a.member_id)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
                let existing = sqlx::query(
                    "SELECT id,state,kind,target_doc IS NULL AS detached
                     FROM docs_access_requests WHERE requester=$1 AND address_id=$2",
                )
                .bind(a.member_id)
                .bind(a.document_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
                if existing.is_none()
                    && sqlx::query_scalar::<_, i64>(
                        "SELECT count(*) FROM docs_access_requests WHERE requester=$1",
                    )
                    .bind(a.member_id)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(db_error)?
                        >= 50
                {
                    return Err(DomainError::Unprocessable {
                        code: "ACCESS_REQUEST_LIMIT",
                        message: "7일 동안 최대 50개 주소에 신청할 수 있습니다.".into(),
                    });
                }
                if existing.as_ref().is_some_and(|r| {
                    r.get::<&str, _>("state") == "pending"
                        && r.get::<&str, _>("kind") != kind.as_str()
                }) {
                    return Err(stale());
                }
                if existing.is_none_or(|r| {
                    r.get::<&str, _>("state") != "pending"
                        && (r.get::<bool, _>("detached") || previous == Some(r.get("id")))
                }) {
                    let eligible = match self.lock_document(&mut tx, a, true).await {
                        Ok((file, owner, _)) if owner != a.member_id => kind
                            .grant(current(&mut tx, file, a.member_id).await?)
                            .is_some(),
                        Ok(_) | Err(DomainError::NotFound { .. }) => false,
                        Err(e) => return Err(e),
                    };
                    if !eligible && kind != Permission::View {
                        return Err(unavailable());
                    }
                    sqlx::query(
                        "INSERT INTO docs_access_requests (requester,address_id,target_doc,kind)
                    VALUES ($1,$2,$3,$4) ON CONFLICT (requester,address_id) DO UPDATE
                    SET id=excluded.id,kind=excluded.kind,state='pending',
                        target_doc=excluded.target_doc,requested_at=excluded.requested_at
                    WHERE docs_access_requests.state<>'pending' AND
                        (docs_access_requests.id=$5 OR docs_access_requests.target_doc IS NULL)",
                    )
                    .bind(a.member_id)
                    .bind(a.document_id)
                    .bind(eligible.then_some(a.document_id))
                    .bind(kind.as_str())
                    .bind(previous)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_error)?;
                }
            }
        }
        let row = sqlx::query(
            "SELECT id,kind,state,
                    EXTRACT(EPOCH FROM requested_at+interval '7 days')::bigint AS expires_at
            FROM docs_access_requests WHERE requester=$1 AND address_id=$2
            AND (state='pending' OR target_doc IS NOT NULL) AND requested_at>now()-interval '7 days'",
            )
            .bind(a.member_id).bind(a.document_id).fetch_optional(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        row.map(|r| {
            Ok(RequestStatus {
                id: r.get("id"),
                expires_at: r.get("expires_at"),
                kind: Permission::parse(r.get("kind"))?,
                state: r.get("state"),
            })
        })
        .transpose()
    }

    pub(super) async fn do_pending_requests(
        &self,
        a: DocumentAccess,
    ) -> Result<Vec<PendingRequest>, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, owner, _) = self.lock_document(&mut tx, a, false).await?;
        if owner != a.member_id {
            return Err(unavailable());
        }
        let rows = sqlx::query(
            "SELECT r.id,r.kind,COALESCE(ms.display_name,m.google_name) AS name,
                    EXTRACT(EPOCH FROM r.requested_at+interval '7 days')::bigint AS expires_at
            FROM docs_access_requests r JOIN members m ON m.id=r.requester
            LEFT JOIN member_settings ms ON ms.member_id=m.id
            WHERE r.target_doc=$1 AND r.state='pending' AND NOT m.suspended AND m.withdrawn_at IS NULL
            AND r.requested_at>now()-interval '7 days' ORDER BY r.requested_at,r.id",
            )
            .bind(a.document_id).fetch_all(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        rows.into_iter()
            .map(|r| {
                let name = r.get::<&str, _>("name").trim();
                Ok(PendingRequest {
                    id: r.get("id"),
                    expires_at: r.get("expires_at"),
                    kind: Permission::parse(r.get("kind"))?,
                    name: if name.contains('@') || name.is_empty() {
                        "회원".into()
                    } else {
                        name.into()
                    },
                })
            })
            .collect()
    }

    pub(super) async fn do_decide_request(
        &self,
        a: DocumentAccess,
        request: Uuid,
        kind: Permission,
        approve: bool,
        download_allowed: bool,
    ) -> Result<(), DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (file, owner, _) = self.lock_document(&mut tx, a, true).await?;
        if owner != a.member_id {
            return Err(unavailable());
        }
        if approve != download_allowed {
            return Err(DomainError::Unprocessable {
                code: "DOWNLOAD_CONFIRMATION",
                message: "승인 시 다운로드 허용을 확인하세요.".into(),
            });
        }
        let member: Uuid = sqlx::query_scalar(
            "SELECT m.id FROM docs_access_requests r JOIN members m ON m.id=r.requester
            WHERE r.target_doc=$1 AND r.id=$2 AND m.id<>$3
              AND NOT m.suspended AND m.withdrawn_at IS NULL FOR SHARE OF m",
        )
        .bind(a.document_id)
        .bind(request)
        .bind(owner)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or_else(stale)?;
        // 먼저 공유를 잠근다. 드라이브에서 공유를 직접 변경할 때도 공유 → 요청 순서로 잠근다.
        let grant = kind
            .grant(current(&mut tx, file, member).await?)
            .ok_or_else(stale)?;
        sqlx::query(
            "SELECT id FROM docs_access_requests
             WHERE target_doc=$1 AND id=$2 AND kind=$3 AND state='pending'
            AND requested_at>clock_timestamp()-interval '7 days' FOR UPDATE",
        )
        .bind(a.document_id)
        .bind(request)
        .bind(kind.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?
        .ok_or_else(stale)?;
        if approve {
            PgSharingRepository::store_grant(&mut tx, file, member, grant, self.clock.now())
                .await?;
        }
        // 공유 변경으로 무효화된 연결 중 이 트랜잭션이 처리한 번호에만 결과를 연결한다.
        sqlx::query("UPDATE docs_access_requests SET state=$2,target_doc=$3 WHERE id=$1")
            .bind(request)
            .bind(if approve { "approved" } else { "declined" })
            .bind(a.document_id)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)
    }
}
