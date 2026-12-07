use std::collections::HashMap;

use async_trait::async_trait;
use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::Deserialize;
use tokio::sync::RwLock;
use url::Url;

use naru_core::application::ports::{GoogleOidcClient, OAuthLoginAttempt, OAuthTxStore};
use naru_core::domain::auth::GoogleOidcIdentity;
use naru_core::domain::error::DomainError;

const GOOGLE_AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_JWKS_ENDPOINT: &str = "https://www.googleapis.com/oauth2/v3/certs";

/// 메모리 기반 일회용 OAuth 트랜잭션 저장소 (1차 단일 서버 운영용).
#[derive(Default)]
pub struct InMemoryOAuthTxStore {
    entries: RwLock<HashMap<String, OAuthLoginAttempt>>,
}

impl InMemoryOAuthTxStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl OAuthTxStore for InMemoryOAuthTxStore {
    async fn save(&self, attempt: OAuthLoginAttempt) -> Result<(), DomainError> {
        let now = Utc::now();
        let mut guard = self.entries.write().await;
        guard.retain(|_, v| v.expires_at > now);
        guard.insert(attempt.state.clone(), attempt);
        Ok(())
    }

    async fn take(&self, state: &str) -> Result<Option<OAuthLoginAttempt>, DomainError> {
        let mut guard = self.entries.write().await;
        Ok(guard.remove(state))
    }
}

/// 실제 Google OIDC 기밀 클라이언트 (Authorization Code + PKCE S256 + JWKS RS256 검증).
pub struct HttpGoogleOidcClient {
    http: reqwest::Client,
    client_id: String,
    client_secret: String,
    redirect_uri: String,
}

#[derive(Debug, Deserialize)]
struct GoogleTokenResponse {
    id_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JwkSet {
    keys: Vec<JwkKey>,
}

#[derive(Debug, Deserialize)]
struct JwkKey {
    kid: Option<String>,
    n: Option<String>,
    e: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GoogleIdTokenClaims {
    sub: String,
    email: String,
    #[serde(default)]
    email_verified: bool,
    #[serde(default)]
    name: String,
    picture: Option<String>,
    nonce: Option<String>,
    iss: String,
}

impl HttpGoogleOidcClient {
    pub fn new(client_id: String, client_secret: String, redirect_uri: String) -> Self {
        Self {
            http: reqwest::Client::new(),
            client_id,
            client_secret,
            redirect_uri,
        }
    }
}

#[async_trait]
impl GoogleOidcClient for HttpGoogleOidcClient {
    fn build_authorize_url(
        &self,
        state: &str,
        nonce: &str,
        pkce_challenge: &str,
    ) -> Result<String, DomainError> {
        if self.client_id.trim().is_empty() {
            return Err(DomainError::Internal(
                "GOOGLE_CLIENT_ID가 설정되지 않았습니다.".to_string(),
            ));
        }

        let mut url = Url::parse(GOOGLE_AUTH_ENDPOINT)
            .map_err(|e| DomainError::Internal(format!("Google 인증 URL 파싱 실패: {e}")))?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", "openid email profile")
            .append_pair("state", state)
            .append_pair("nonce", nonce)
            .append_pair("code_challenge", pkce_challenge)
            .append_pair("code_challenge_method", "S256");

        Ok(url.into())
    }

    async fn exchange_code_and_verify(
        &self,
        code: &str,
        pkce_verifier: &str,
        expected_nonce: &str,
    ) -> Result<GoogleOidcIdentity, DomainError> {
        if self.client_id.trim().is_empty() || self.client_secret.trim().is_empty() {
            return Err(DomainError::Internal(
                "Google OAuth 클라이언트 설정이 누락되었습니다.".to_string(),
            ));
        }

        let resp = self
            .http
            .post(GOOGLE_TOKEN_ENDPOINT)
            .form(&[
                ("code", code),
                ("client_id", &self.client_id),
                ("client_secret", &self.client_secret),
                ("redirect_uri", &self.redirect_uri),
                ("grant_type", "authorization_code"),
                ("code_verifier", pkce_verifier),
            ])
            .send()
            .await
            .map_err(|_| DomainError::Unauthorized {
                code: "GOOGLE_TOKEN_EXCHANGE_FAILED",
                message: "Google 인증 코드 교환에 실패했습니다.".to_string(),
            })?;

        if !resp.status().is_success() {
            return Err(DomainError::Unauthorized {
                code: "GOOGLE_TOKEN_EXCHANGE_FAILED",
                message: "Google 인증 코드 교환이 거부되었습니다.".to_string(),
            });
        }

        let token_body: GoogleTokenResponse =
            resp.json().await.map_err(|_| DomainError::Unauthorized {
                code: "GOOGLE_TOKEN_PARSE_FAILED",
                message: "Google 토큰 응답을 해석할 수 없습니다.".to_string(),
            })?;

        let id_token = token_body
            .id_token
            .ok_or_else(|| DomainError::Unauthorized {
                code: "GOOGLE_ID_TOKEN_MISSING",
                message: "Google ID 토큰이 응답에 포함되지 않았습니다.".to_string(),
            })?;

        let header = decode_header(&id_token).map_err(|_| DomainError::Unauthorized {
            code: "INVALID_ID_TOKEN",
            message: "Google ID 토큰 헤더가 유효하지 않습니다.".to_string(),
        })?;
        let kid = header.kid.ok_or_else(|| DomainError::Unauthorized {
            code: "INVALID_ID_TOKEN",
            message: "Google ID 토큰에 kid가 없습니다.".to_string(),
        })?;

        let jwks: JwkSet = self
            .http
            .get(GOOGLE_JWKS_ENDPOINT)
            .send()
            .await
            .map_err(|_| DomainError::Internal("Google JWKS 조회에 실패했습니다.".to_string()))?
            .json()
            .await
            .map_err(|_| DomainError::Internal("Google JWKS 파싱에 실패했습니다.".to_string()))?;

        let jwk = jwks
            .keys
            .into_iter()
            .find(|k| k.kid.as_deref() == Some(kid.as_str()))
            .ok_or_else(|| DomainError::Unauthorized {
                code: "INVALID_ID_TOKEN",
                message: "일치하는 Google 서명 키를 찾을 수 없습니다.".to_string(),
            })?;

        let (Some(n), Some(e)) = (jwk.n, jwk.e) else {
            return Err(DomainError::Unauthorized {
                code: "INVALID_ID_TOKEN",
                message: "Google 공개 키 구성 요소가 누락되었습니다.".to_string(),
            });
        };

        let decoding_key =
            DecodingKey::from_rsa_components(&n, &e).map_err(|_| DomainError::Unauthorized {
                code: "INVALID_ID_TOKEN",
                message: "Google 공개 키 생성에 실패했습니다.".to_string(),
            })?;

        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[self.client_id.as_str()]);
        validation.set_issuer(&["https://accounts.google.com", "accounts.google.com"]);

        let decoded = decode::<GoogleIdTokenClaims>(&id_token, &decoding_key, &validation)
            .map_err(|_| DomainError::Unauthorized {
                code: "INVALID_ID_TOKEN",
                message: "Google ID 토큰 서명 또는 클레임 검증에 실패했습니다.".to_string(),
            })?;

        let claims = decoded.claims;
        if claims.iss != "https://accounts.google.com" && claims.iss != "accounts.google.com" {
            return Err(DomainError::Unauthorized {
                code: "INVALID_ID_TOKEN",
                message: "Google ID 토큰 발급자가 유효하지 않습니다.".to_string(),
            });
        }
        if claims.nonce.as_deref() != Some(expected_nonce) {
            return Err(DomainError::Unauthorized {
                code: "INVALID_ID_TOKEN",
                message: "Google ID 토큰 nonce가 일치하지 않습니다.".to_string(),
            });
        }

        let display_fallback = if claims.name.trim().is_empty() {
            claims.email.clone()
        } else {
            claims.name
        };

        Ok(GoogleOidcIdentity {
            subject: claims.sub,
            email: claims.email,
            email_verified: claims.email_verified,
            name: display_fallback,
            photo_url: claims.picture,
        })
    }
}
