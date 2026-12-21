//! Cache lookups for prompt-hash keyed reference sheets and panel plates.

use std::{collections::HashMap, fs, path::Path};

use agent_knights_artifacts::{ArtReferenceSet, PanelImage, PanelImages, PanelPrompt, ReferenceImage};
use anyhow::{Context, Result};
use serde::Serialize;

use super::ReferenceSpec;

pub fn write_manifest<T: Serialize>(out_dir: &Path, file_name: &str, value: &T) -> Result<()> {
    let json = serde_json::to_string_pretty(value).with_context(|| format!("serialize {file_name}"))?;
    let path = out_dir.join(file_name);
    fs::write(&path, format!("{json}\n")).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

pub fn load_existing_references(out_dir: &Path) -> HashMap<String, ReferenceImage> {
    fs::read_to_string(out_dir.join("art-references.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<ArtReferenceSet>(&text).ok())
        .map(|set| {
            set.images
                .into_iter()
                .map(|image| (image.reference_id.clone(), image))
                .collect()
        })
        .unwrap_or_default()
}

pub fn load_existing_panels(out_dir: &Path) -> HashMap<String, PanelImage> {
    fs::read_to_string(out_dir.join("panel-images.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<PanelImages>(&text).ok())
        .map(|set| set.panels.into_iter().map(|panel| (panel.panel_id.clone(), panel)).collect())
        .unwrap_or_default()
}

pub fn reference_cache_hit(existing: &ReferenceImage, spec: &ReferenceSpec, model: &str, out_dir: &Path) -> bool {
    existing.kind == spec.kind
        && existing.prompt_hash == spec.prompt_hash
        && existing.model.as_deref() == Some(model)
        && existing
            .image_path
            .as_deref()
            .is_some_and(|path| out_dir.join(path).is_file())
}

pub fn panel_cache_hit(existing: &PanelImage, prompt: &PanelPrompt, model: &str, out_dir: &Path) -> bool {
    existing.prompt_hash == prompt.prompt_hash
        && existing.model.as_deref() == Some(model)
        && out_dir.join(&existing.image_path).is_file()
}
