use axum::{
    http::{StatusCode, Uri, header},
    response::{Html, IntoResponse, Response},
};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "../../../ui/dist"]
#[allow_missing = true]
struct ClientAssets;

const FALLBACK_HTML: &str = r#"<!doctype html>
<html lang="en">
  <head><meta charset="utf-8"><title>Control Tower</title></head>
  <body>
    <div id="root">Control Tower UI is not built. Run <code>pnpm install &amp;&amp; pnpm build</code> in <code>public/apps/agent-space/ui</code>.</div>
  </body>
</html>
"#;

/// Serves the embedded Vite build, falling back to index.html for SPA routes.
pub async fn dashboard_fallback(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path == "api" || path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, "404").into_response();
    }
    if path.is_empty() {
        return index_html();
    }

    match ClientAssets::get(path) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.as_ref())], content.data).into_response()
        }
        None if path.contains('.') => (StatusCode::NOT_FOUND, "404").into_response(),
        None => index_html(),
    }
}

fn index_html() -> Response {
    let mut response = match ClientAssets::get("index.html") {
        Some(content) => Html(content.data).into_response(),
        None => Html(FALLBACK_HTML).into_response(),
    };
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        "frame-ancestors 'none'".parse().expect("static CSP header is valid"),
    );
    response
}
