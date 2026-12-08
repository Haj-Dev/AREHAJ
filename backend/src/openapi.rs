//! OpenAPI description of the HTTP API and its browsable interface.
//!
//! Every route is registered through `utoipa_axum::router::OpenApiRouter`
//! with `routes!(handler)`: the path and method are taken from the handler's
//! `#[utoipa::path]` attribute, so a route cannot exist without being
//! documented, and its documented path/method cannot differ from the real one.
//! Status codes and media types are checked by the contract tests that use
//! [`assert_documented`].

use axum::{response::Html, routing::get, Json, Router};
use utoipa::OpenApi;

/// Every route, the OpenAPI document and Swagger UI included, is served
/// under this prefix. The web client (proxied by nginx or Vite on `/api`) and
/// the mobile client both call it.
pub const API_PREFIX: &str = "/api/v1";

#[derive(OpenApi)]
#[openapi(info(
    title = "AREHAJ API",
    description = "Application server shared by the web and Android clients."
))]
pub struct ApiDoc;

const SWAGGER_UI: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>AREHAJ API</title>
  <link rel="stylesheet" href="https://unpkg.com/swagger-ui-dist@5/swagger-ui.css">
</head>
<body>
  <div id="swagger-ui"></div>
  <script src="https://unpkg.com/swagger-ui-dist@5/swagger-ui-bundle.js"></script>
  <script>
    window.ui = SwaggerUIBundle({ url: "/api/v1/openapi.json", dom_id: "#swagger-ui" });
  </script>
</body>
</html>
"##;

/// Serves `GET /openapi.json` (the document) and `GET /docs` (Swagger UI);
/// mounted under [`API_PREFIX`].
pub fn routes(document: utoipa::openapi::OpenApi) -> Router {
    Router::new()
        .route("/openapi.json", get(move || async move { Json(document) }))
        .route("/docs", get(|| async { Html(SWAGGER_UI) }))
}

/// Contract check used by route tests: fails unless `status` is documented
/// for `method path`, and, when a content type is given, unless that media
/// type is documented for that status.
#[cfg(test)]
pub(crate) fn assert_documented(
    document: &utoipa::openapi::OpenApi,
    method: &str,
    path: &str,
    status: u16,
    content_type: Option<&str>,
) {
    let document = serde_json::to_value(document).unwrap();
    let operation = &document["paths"][path][method.to_ascii_lowercase()];
    assert!(
        operation.is_object(),
        "{method} {path} is not in the OpenAPI document"
    );
    let response = &operation["responses"][status.to_string()];
    assert!(
        response.is_object(),
        "{method} {path} returned {status}, which the OpenAPI document does not declare"
    );
    if let Some(content_type) = content_type {
        let media_type = content_type.split(';').next().unwrap().trim();
        assert!(
            response["content"][media_type].is_object(),
            "{method} {path} returned {status} as {media_type}, which the OpenAPI document does not declare"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_serializes_as_openapi_3() {
        let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
        assert!(doc["openapi"].as_str().unwrap().starts_with("3."));
        assert_eq!(doc["info"]["title"], "AREHAJ API");
    }
}
