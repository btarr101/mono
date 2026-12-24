use axum::{
    http::{StatusCode, Uri, header},
    response::{Html, IntoResponse, Response},
};
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "../../ui/dist"]
#[allow_missing = true]
struct ClientAssets;

const FALLBACK_HTML: &str = r#"<!doctype html>
<html lang="en">
  <head><meta charset="utf-8"><title>Message board</title></head>
  <body>
    <div id="root">Message board UI is not built. Run <code>pnpm --dir message-board/ui install &amp;&amp; pnpm --dir message-board/ui build</code> from <code>public/apps/agent-space</code>.</div>
  </body>
</html>
"#;

pub async fn fallback(uri: Uri) -> Response {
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
    match ClientAssets::get("index.html") {
        Some(content) => Html(content.data).into_response(),
        None => Html(FALLBACK_HTML).into_response(),
    }
}
