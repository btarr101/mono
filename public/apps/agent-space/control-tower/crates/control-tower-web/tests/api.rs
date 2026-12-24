use axum::{
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
};
use control_tower_plugin::ControlTowerPluginHost;
use control_tower_web::ControlTowerWeb;
use http_body_util::BodyExt;
use tower::ServiceExt;

fn app() -> ControlTowerWeb {
    ControlTowerWeb::new(ControlTowerPluginHost::empty())
}

async fn body_text(response: Response) -> String {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn request(web: &ControlTowerWeb, request: Request<Body>) -> Response {
    web.router().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn index_serves_html_shell() {
    let web = app();
    let response = request(&web, Request::builder().uri("/").body(Body::empty()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert_eq!(
        response.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
        "frame-ancestors 'none'"
    );
    assert!(body_text(response).await.contains("id=\"root\""));
}

#[tokio::test]
async fn only_plugin_metadata_is_exposed_by_the_host() {
    let web = app();
    let response = request(&web, Request::builder().uri("/api/plugins").body(Body::empty()).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_text(response).await, "[]");

    for path in ["/api/state", "/api/notify", "/api/message-board/posts"] {
        let response = request(&web, Request::builder().uri(path).body(Body::empty()).unwrap()).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "unexpected host API route: {path}");
    }
}
