use axum::{Json, Router, extract::State, routing::get};
use control_tower_plugin::{ControlTowerPluginHost, PluginInfo};

use crate::assets::dashboard_fallback;

#[derive(Clone)]
pub struct ControlTowerWeb {
    plugins: ControlTowerPluginHost,
}

impl ControlTowerWeb {
    pub fn new(plugins: ControlTowerPluginHost) -> Self {
        Self { plugins }
    }

    pub fn router(&self) -> Router {
        Router::new()
            .route("/api/plugins", get(plugins))
            .fallback(dashboard_fallback)
            .with_state(self.clone())
    }
}

async fn plugins(State(web): State<ControlTowerWeb>) -> Json<Vec<PluginInfo>> {
    Json(web.plugins.list().await)
}
