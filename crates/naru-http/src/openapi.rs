use utoipa::OpenApi;

use crate::error::ErrorBody;
use crate::routes::health::{__path_livez, __path_readyz, HealthResponse};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "NaruWorks API",
        version = "0.1.0",
        description = "NaruWorks 1차 출시(MVP) REST API 및 OIDC OP 명세"
    ),
    paths(livez, readyz),
    components(schemas(HealthResponse, ErrorBody)),
    tags(
        (name = "Health", description = "운영 헬스체크 프로브")
    )
)]
pub struct ApiDoc;
