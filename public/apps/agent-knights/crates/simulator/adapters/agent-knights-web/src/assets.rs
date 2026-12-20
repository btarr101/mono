use axum::{
    http::{StatusCode, Uri, header},
    response::{Html, IntoResponse, Response},
};
use percent_encoding::percent_decode_str;
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "client/dist"]
#[allow_missing = true]
struct ClientAssets;

const INDEX_HTML: &str = "index.html";

pub async fn client_assets_handler(uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let decoded_path = percent_decode_str(raw_path).decode_utf8_lossy();
    let path = decoded_path.as_ref();

    if path == "api" || path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, "404").into_response();
    }

    if path.is_empty() || path == INDEX_HTML {
        return index_html();
    }

    match ClientAssets::get(path) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.as_ref())], content.data).into_response()
        }
        None => {
            if path.contains('.') {
                not_found()
            } else {
                index_html()
            }
        }
    }
}

fn index_html() -> Response {
    match ClientAssets::get(INDEX_HTML) {
        Some(content) => Html(content.data).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            "frontend assets are not built; run `pnpm build` in crates/simulator/adapters/agent-knights-web/client",
        )
            .into_response(),
    }
}

fn not_found() -> Response { (StatusCode::NOT_FOUND, "404").into_response() }
