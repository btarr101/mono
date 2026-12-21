//! Model-backed reference sheets and textless panel plates.
//!
//! `art` compiles deterministic prompts and references; this module spends the
//! API calls, caches results per prompt hash, and records every conditioning
//! image as an artifact. Card art is copied into the artifact directory as
//! `ReferenceKind::Card` entries so every panel traces back to exact images.

mod cache;
mod monochrome;
mod parallel;
mod prompts;

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use agent_knights_artifacts::{
    ArtBible, ArtReferenceSet, CardArtReference, CharacterBible, PanelImage, PanelImages, PanelPrompt, PanelPrompts,
    PanelReference, ReferenceImage, ReferenceKind, SCHEMA_VERSION, image_extension_for_mime, sniff_image_mime,
};
use anyhow::{Context, Result, bail};
use cache::{load_existing_panels, load_existing_references, panel_cache_hit, reference_cache_hit, write_manifest};
use monochrome::{enforce_monochrome_file, to_monochrome_if_needed};
use parallel::parallel_map;
use prompts::{character_sheet_prompt, compose_panel_prompt, compose_reference_prompt, panel_card_art_refs, style_sheet_prompt};
use sha2::{Digest, Sha256};

use crate::google_image::{ImageAttachment, ImageGenerator, ImageRequest};

/// Default concurrent model requests when generating reference sheets/panels.
pub const DEFAULT_IMAGE_PARALLELISM: usize = 3;
/// Artifact file holding the reference sheet/card-art manifest.
pub const ART_REFERENCES_FILE: &str = "art-references.json";
/// Artifact file holding the panel plate manifest.
pub const PANEL_IMAGES_FILE: &str = "panel-images.json";
const STYLE_REFERENCE_ID: &str = "style";
const CARD_ART_GAP: Duration = Duration::from_millis(120);
const IMAGE_REFERENCE_NEGATIVE: &str = "text, labels, speech bubbles, lettering, captions, watermark, signature, frame borders, card frame, card text, logo, photorealistic";

/// Where model-generated images and manifests live, plus cache/parallelism knobs.
#[derive(Clone, Debug)]
pub struct ModelArtOptions {
    pub out_dir: PathBuf,
    /// Regenerate even when a cached image matches the current prompt hash/model.
    pub force: bool,
    pub parallel: usize,
}

impl ModelArtOptions {
    pub fn new(out_dir: impl Into<PathBuf>) -> Self {
        Self {
            out_dir: out_dir.into(),
            force: false,
            parallel: DEFAULT_IMAGE_PARALLELISM,
        }
    }
}

/// Counts for the run summary: generated vs cache-reused images.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelArtStats {
    pub generated_references: usize,
    pub reused_references: usize,
    pub generated_panels: usize,
    pub reused_panels: usize,
}

/// Model-generated art artifacts plus non-fatal warnings (e.g. card art fetch failures).
pub struct ModelArtOutput {
    pub reference_set: ArtReferenceSet,
    pub panel_images: PanelImages,
    pub warnings: Vec<String>,
    pub stats: ModelArtStats,
}

/// Generate/cache the style + character reference sheets and every panel plate.
///
/// Card art is copied into `out_dir/art/references` and included in the
/// reference set; panels are conditioned on the style sheet, character sheets,
/// and exact card art for the cards they depict.
pub fn generate_manga_art(
    art_bible: &ArtBible,
    prompts: &PanelPrompts,
    generator: &dyn ImageGenerator,
    options: &ModelArtOptions,
) -> Result<ModelArtOutput> {
    let out_dir = &options.out_dir;
    fs::create_dir_all(out_dir.join("art/references"))
        .with_context(|| format!("create reference image directory under {}", out_dir.display()))?;
    fs::create_dir_all(out_dir.join("art/panels"))
        .with_context(|| format!("create panel image directory under {}", out_dir.display()))?;

    let model = generator.model().to_owned();
    let mut warnings = Vec::new();
    let mut stats = ModelArtStats::default();
    let existing_references = if options.force {
        HashMap::new()
    } else {
        load_existing_references(out_dir)
    };
    let existing_panels = if options.force {
        HashMap::new()
    } else {
        load_existing_panels(out_dir)
    };
    heal_cached_images(out_dir, existing_references.values(), existing_panels.values())?;

    let reference_specs = build_reference_specs(art_bible, &model);

    let mut card_downloads: Vec<CardDownload> = Vec::new();
    for spec in &reference_specs {
        for attachment in &spec.attachments {
            push_card_download(&mut card_downloads, &attachment.uri, &attachment.card_name);
        }
    }
    for prompt in &prompts.panels {
        for (card_name, uri) in panel_card_art_refs(prompt) {
            push_card_download(&mut card_downloads, &uri, &card_name);
        }
    }
    let downloaded = download_card_assets(&card_downloads, &mut warnings);

    let mut card_reference_images = Vec::new();
    let mut card_ref_id_by_uri = HashMap::new();
    let mut used_card_ids = HashSet::new();
    for download in &card_downloads {
        let Some(asset) = downloaded.get(&download.uri) else {
            continue;
        };
        let reference_id = unique_card_reference_id(&download.card_name, &mut used_card_ids);
        let (card_bytes, card_mime_type) = monochrome_generated(&asset.bytes, &asset.mime_type)?;
        let extension = image_extension_for_mime(&card_mime_type);
        let relative_path = format!("art/references/{reference_id}.{extension}");
        let file_path = out_dir.join(&relative_path);
        fs::write(&file_path, &card_bytes).with_context(|| format!("write {}", file_path.display()))?;
        card_reference_images.push(ReferenceImage {
            reference_id: reference_id.clone(),
            kind: ReferenceKind::Card,
            subject: download.card_name.clone(),
            prompt: format!(
                "Canonical in-universe Magic card art for {} ({})",
                download.card_name, download.uri
            ),
            negative_prompt: String::new(),
            image_path: Some(relative_path),
            image_uri: Some(download.uri.clone()),
            source_refs: vec![format!("card:{}", download.card_name), format!("card_art:{}", download.uri)],
            prompt_hash: hash_parts(&["card", &download.card_name, &download.uri]),
            seed: None,
            model: None,
        });
        card_ref_id_by_uri.insert(download.uri.clone(), reference_id);
    }

    let mut reference_slots: Vec<Option<ReferenceImage>> = vec![None; reference_specs.len()];
    let mut reference_jobs = Vec::new();
    for (index, spec) in reference_specs.iter().enumerate() {
        if let Some(existing) = existing_references.get(&spec.reference_id)
            && reference_cache_hit(existing, spec, &model, out_dir)
        {
            reference_slots[index] = Some(existing.clone());
            stats.reused_references += 1;
        } else {
            reference_jobs.push((index, spec.clone()));
        }
    }
    let generated_references = parallel_map(reference_jobs, options.parallel, |(index, spec)| {
        let reference = generate_reference_image(spec, &downloaded, generator, out_dir)?;
        Ok((*index, reference))
    })?;
    for (index, reference) in generated_references {
        reference_slots[index] = Some(reference);
        stats.generated_references += 1;
    }
    let mut reference_images = reference_slots
        .into_iter()
        .enumerate()
        .map(|(index, slot)| slot.with_context(|| format!("reference slot {index} was not generated")))
        .collect::<Result<Vec<_>>>()?;
    reference_images.extend(card_reference_images);
    let reference_set = ArtReferenceSet {
        schema: format!("ak.art_reference_set.v{SCHEMA_VERSION}"),
        game_id: art_bible.game_id.clone(),
        style: art_bible.style.clone(),
        card_references: art_bible.card_references.clone(),
        images: reference_images,
    };
    // Persist the reference manifest before panels so a panel failure doesn't
    // throw away paid-for reference sheets next run.
    write_manifest(out_dir, ART_REFERENCES_FILE, &reference_set)?;

    let mut reference_assets: HashMap<String, ImageAttachment> = HashMap::new();
    for reference in &reference_set.images {
        let Some(relative_path) = reference.image_path.as_deref() else {
            continue;
        };
        let path = out_dir.join(relative_path);
        let bytes = fs::read(&path).with_context(|| format!("read reference image {}", path.display()))?;
        let mime_type = sniff_image_mime(&bytes)
            .map(str::to_owned)
            .unwrap_or_else(|| "image/png".to_owned());
        reference_assets.insert(reference.reference_id.clone(), ImageAttachment { mime_type, bytes });
    }
    let character_refs = reference_specs
        .iter()
        .filter_map(|spec| {
            spec.seat
                .map(|seat| (seat, (spec.reference_id.clone(), spec.subject.clone())))
        })
        .collect::<HashMap<_, _>>();
    let panel_inputs = PanelInputContext {
        reference_assets: &reference_assets,
        character_refs: &character_refs,
        card_ref_id_by_uri: &card_ref_id_by_uri,
    };

    let mut panel_slots: Vec<Option<PanelImage>> = vec![None; prompts.panels.len()];
    let mut panel_jobs = Vec::new();
    for (index, prompt) in prompts.panels.iter().enumerate() {
        if let Some(existing) = existing_panels.get(&prompt.panel_id)
            && panel_cache_hit(existing, prompt, &model, out_dir)
        {
            panel_slots[index] = Some(existing.clone());
            stats.reused_panels += 1;
        } else {
            panel_jobs.push((index, prompt.clone()));
        }
    }
    let generated_panels = parallel_map(panel_jobs, options.parallel, |(index, prompt)| {
        let panel = generate_panel_image(prompt, &panel_inputs, generator, out_dir)?;
        Ok((*index, panel))
    })?;
    for (index, panel) in generated_panels {
        panel_slots[index] = Some(panel);
        stats.generated_panels += 1;
    }
    let panels = panel_slots
        .into_iter()
        .enumerate()
        .map(|(index, slot)| slot.with_context(|| format!("panel slot {index} was not generated")))
        .collect::<Result<Vec<_>>>()?;
    let panel_images = PanelImages {
        schema: format!("ak.panel_images.v{SCHEMA_VERSION}"),
        game_id: prompts.game_id.clone(),
        backend: format!("{}:{}", generator.provider(), generator.model()),
        panels,
    };
    write_manifest(out_dir, PANEL_IMAGES_FILE, &panel_images)?;

    Ok(ModelArtOutput {
        reference_set,
        panel_images,
        warnings,
        stats,
    })
}

struct PanelInputContext<'a> {
    reference_assets: &'a HashMap<String, ImageAttachment>,
    character_refs: &'a HashMap<usize, (String, String)>,
    card_ref_id_by_uri: &'a HashMap<String, String>,
}

#[derive(Clone)]
struct CardDownload {
    uri: String,
    card_name: String,
}

#[derive(Clone)]
struct CardAttachmentSpec {
    card_name: String,
    uri: String,
}

#[derive(Clone)]
struct ReferenceSpec {
    reference_id: String,
    kind: ReferenceKind,
    seat: Option<usize>,
    subject: String,
    prompt: String,
    negative_prompt: String,
    aspect_ratio: String,
    source_refs: Vec<String>,
    attachments: Vec<CardAttachmentSpec>,
    prompt_hash: String,
}

fn build_reference_specs(art_bible: &ArtBible, model: &str) -> Vec<ReferenceSpec> {
    let mut specs = Vec::with_capacity(art_bible.characters.len() + 1);

    let commander_attachments = art_bible
        .characters
        .iter()
        .filter_map(|character| character_commander_card(art_bible, character))
        .filter_map(card_attachment_spec)
        .collect::<Vec<_>>();
    let style_attachments = dedup_card_attachments(commander_attachments);
    let style_source_refs = art_bible
        .characters
        .iter()
        .flat_map(|character| {
            let mut refs = vec![format!("seat:{}:{}", character.seat, character.player_name)];
            if let Some(card) = character_commander_card(art_bible, character) {
                refs.extend(card_source_refs(card));
            }
            refs
        })
        .collect::<Vec<_>>();
    let mut style_spec = ReferenceSpec {
        reference_id: STYLE_REFERENCE_ID.to_owned(),
        kind: ReferenceKind::Style,
        seat: None,
        subject: "Visual style sheet and character lineup".to_owned(),
        prompt: style_sheet_prompt(art_bible),
        negative_prompt: IMAGE_REFERENCE_NEGATIVE.to_owned(),
        aspect_ratio: "16:9".to_owned(),
        source_refs: dedup_strings(style_source_refs),
        attachments: style_attachments,
        prompt_hash: String::new(),
    };
    style_spec.prompt_hash = reference_prompt_hash(&style_spec, model);
    specs.push(style_spec);

    for character in &art_bible.characters {
        let attachments = character_commander_card(art_bible, character)
            .and_then(card_attachment_spec)
            .into_iter()
            .collect();
        let mut source_refs = vec![format!("seat:{}:{}", character.seat, character.player_name)];
        if let Some(card) = character_commander_card(art_bible, character) {
            source_refs.extend(card_source_refs(card));
        }
        let mut spec = ReferenceSpec {
            reference_id: format!("character-seat-{}", character.seat),
            kind: ReferenceKind::Character,
            seat: Some(character.seat),
            subject: character.player_name.clone(),
            prompt: character_sheet_prompt(character),
            negative_prompt: IMAGE_REFERENCE_NEGATIVE.to_owned(),
            aspect_ratio: "3:4".to_owned(),
            source_refs: dedup_strings(source_refs),
            attachments,
            prompt_hash: String::new(),
        };
        spec.prompt_hash = reference_prompt_hash(&spec, model);
        specs.push(spec);
    }

    specs
}

fn generate_reference_image(
    spec: &ReferenceSpec,
    downloaded: &HashMap<String, ImageAttachment>,
    generator: &dyn ImageGenerator,
    out_dir: &Path,
) -> Result<ReferenceImage> {
    let mut attachments = Vec::new();
    let mut labels = Vec::new();
    for attachment in &spec.attachments {
        if let Some(asset) = downloaded.get(&attachment.uri) {
            labels.push(format!("in-universe card art for {}", attachment.card_name));
            attachments.push(asset.clone());
        }
    }

    let request = ImageRequest {
        prompt: compose_reference_prompt(spec, &labels),
        aspect_ratio: spec.aspect_ratio.clone(),
        reference_images: attachments,
        seed: None,
    };
    let image = generator
        .generate(&request)
        .with_context(|| format!("generate reference image `{}`", spec.reference_id))?;
    let (bytes, mime_type) = monochrome_generated(&image.bytes, &image.mime_type)?;
    let extension = image_extension_for_mime(&mime_type);
    let relative_path = format!("art/references/{}.{extension}", spec.reference_id);
    let path = out_dir.join(&relative_path);
    fs::write(&path, &bytes).with_context(|| format!("write {}", path.display()))?;

    Ok(ReferenceImage {
        reference_id: spec.reference_id.clone(),
        kind: spec.kind,
        subject: spec.subject.clone(),
        prompt: spec.prompt.clone(),
        negative_prompt: spec.negative_prompt.clone(),
        image_path: Some(relative_path),
        image_uri: None,
        source_refs: spec.source_refs.clone(),
        prompt_hash: spec.prompt_hash.clone(),
        seed: None,
        model: Some(generator.model().to_owned()),
    })
}

fn generate_panel_image(
    prompt: &PanelPrompt,
    inputs: &PanelInputContext<'_>,
    generator: &dyn ImageGenerator,
    out_dir: &Path,
) -> Result<PanelImage> {
    let mut attachments = Vec::new();
    let mut labels = Vec::new();
    let mut reference_ids = Vec::new();

    if let Some(style) = inputs.reference_assets.get(STYLE_REFERENCE_ID) {
        attachments.push(style.clone());
        labels.push("manga style sheet".to_owned());
        push_unique(&mut reference_ids, STYLE_REFERENCE_ID.to_owned());
    }

    let mut seen_seats = HashSet::new();
    for reference in &prompt.references {
        let PanelReference::Seat { seat, player_name } = reference else {
            continue;
        };
        let seat = *seat;
        if !seen_seats.insert(seat) {
            continue;
        }
        let Some((reference_id, subject)) = inputs.character_refs.get(&seat) else {
            continue;
        };
        let Some(asset) = inputs.reference_assets.get(reference_id) else {
            continue;
        };
        attachments.push(asset.clone());
        let display_name = if player_name.trim().is_empty() {
            subject.as_str()
        } else {
            player_name.trim()
        };
        labels.push(format!("character reference sheet for {display_name}"));
        push_unique(&mut reference_ids, reference_id.clone());
    }

    for (card_name, uri) in panel_card_art_refs(prompt) {
        let Some(reference_id) = inputs.card_ref_id_by_uri.get(&uri) else {
            continue;
        };
        let Some(asset) = inputs.reference_assets.get(reference_id) else {
            continue;
        };
        attachments.push(asset.clone());
        labels.push(format!("in-world card art for {card_name}"));
        push_unique(&mut reference_ids, reference_id.clone());
    }

    let request = ImageRequest {
        prompt: compose_panel_prompt(prompt, &labels),
        aspect_ratio: prompt.aspect_ratio.clone(),
        reference_images: attachments,
        seed: Some(prompt.seed),
    };
    let image = generator
        .generate(&request)
        .with_context(|| format!("generate panel image `{}`", prompt.panel_id))?;
    let (bytes, mime_type) = monochrome_generated(&image.bytes, &image.mime_type)?;
    let extension = image_extension_for_mime(&mime_type);
    let panel_slug = sanitize_id(&prompt.panel_id);
    let panel_slug = if panel_slug.is_empty() {
        "panel".to_owned()
    } else {
        panel_slug
    };
    let relative_path = format!("art/panels/{panel_slug}.{extension}");
    let path = out_dir.join(&relative_path);
    fs::write(&path, &bytes).with_context(|| format!("write {}", path.display()))?;

    Ok(PanelImage {
        panel_id: prompt.panel_id.clone(),
        image_path: relative_path,
        prompt_hash: prompt.prompt_hash.clone(),
        seed: Some(prompt.seed),
        reference_ids,
        model: Some(generator.model().to_owned()),
    })
}

fn monochrome_generated(bytes: &[u8], original_mime_type: &str) -> Result<(Vec<u8>, String)> {
    match to_monochrome_if_needed(bytes)? {
        Some(mono) => Ok((mono.bytes, mono.mime_type.to_owned())),
        None => Ok((bytes.to_vec(), original_mime_type.to_owned())),
    }
}

fn heal_cached_images<'a>(
    out_dir: &Path,
    references: impl IntoIterator<Item = &'a ReferenceImage>,
    panels: impl IntoIterator<Item = &'a PanelImage>,
) -> Result<()> {
    let mut paths = HashSet::new();
    for reference in references {
        let generated = match reference.kind {
            ReferenceKind::Character | ReferenceKind::Style => true,
            ReferenceKind::Card => false,
        };
        if generated && let Some(relative_path) = reference.image_path.as_deref() {
            paths.insert(out_dir.join(relative_path));
        }
    }
    for panel in panels {
        paths.insert(out_dir.join(&panel.image_path));
    }
    for path in paths {
        if path.is_file() {
            enforce_monochrome_file(&path)?;
        }
    }
    Ok(())
}

fn reference_prompt_hash(spec: &ReferenceSpec, model: &str) -> String {
    let kind = reference_kind_name(spec.kind);
    hash_parts(&[
        model,
        kind,
        &spec.reference_id,
        &spec.subject,
        &spec.prompt,
        &spec.negative_prompt,
        &spec.aspect_ratio,
        &spec.source_refs.join("|"),
    ])
}

fn reference_kind_name(kind: ReferenceKind) -> &'static str {
    match kind {
        ReferenceKind::Character => "character",
        ReferenceKind::Style => "style",
        ReferenceKind::Card => "card",
    }
}

fn hash_parts(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn character_commander_card<'a>(art_bible: &'a ArtBible, character: &CharacterBible) -> Option<&'a CardArtReference> {
    character.motifs.iter().find_map(|motif| {
        let wanted = normalize_card_name(motif);
        art_bible
            .card_references
            .iter()
            .find(|card| normalize_card_name(&card.name) == wanted)
    })
}

fn card_attachment_spec(card: &CardArtReference) -> Option<CardAttachmentSpec> {
    let uri = card.image_uri_art_crop.as_deref().or(card.image_uri_normal.as_deref())?;
    if !is_http_uri(uri) {
        return None;
    }
    Some(CardAttachmentSpec {
        card_name: card.name.clone(),
        uri: uri.to_owned(),
    })
}

fn card_source_refs(card: &CardArtReference) -> Vec<String> {
    let mut refs = vec![
        format!("card:{}", card.name),
        format!(
            "card_ref:{}:{}:{}",
            card.set,
            card.collector_number.as_deref().unwrap_or("?"),
            card.in_universe
        ),
    ];
    if let Some(uri) = &card.image_uri_art_crop {
        refs.push(format!("card_art:{uri}"));
    }
    if let Some(uri) = &card.image_uri_normal {
        refs.push(format!("card_image:{uri}"));
    }
    refs
}

fn normalize_card_name(name: &str) -> String {
    name.split("//")
        .next()
        .unwrap_or(name)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn dedup_card_attachments(attachments: Vec<CardAttachmentSpec>) -> Vec<CardAttachmentSpec> {
    let mut seen = HashSet::new();
    attachments
        .into_iter()
        .filter(|attachment| seen.insert(attachment.uri.clone()))
        .collect()
}

fn dedup_strings(values: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    values.into_iter().filter(|value| seen.insert(value.clone())).collect()
}

fn push_unique(values: &mut Vec<String>, value: String) {
    if !values.contains(&value) {
        values.push(value);
    }
}

fn push_card_download(downloads: &mut Vec<CardDownload>, uri: &str, card_name: &str) {
    if !is_http_uri(uri) || downloads.iter().any(|download| download.uri == uri) {
        return;
    }
    downloads.push(CardDownload {
        uri: uri.to_owned(),
        card_name: card_name.to_owned(),
    });
}

fn is_http_uri(uri: &str) -> bool { uri.starts_with("https://") || uri.starts_with("http://") }

fn unique_card_reference_id(card_name: &str, used: &mut HashSet<String>) -> String {
    let slug = sanitize_id(card_name);
    let base = if slug.is_empty() {
        "card-art".to_owned()
    } else {
        format!("card-{slug}")
    };
    let mut candidate = base.clone();
    let mut suffix = 2;
    while !used.insert(candidate.clone()) {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    candidate
}

fn sanitize_id(text: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

fn download_card_assets(downloads: &[CardDownload], warnings: &mut Vec<String>) -> HashMap<String, ImageAttachment> {
    if downloads.is_empty() {
        return HashMap::new();
    }
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            warnings.push(format!("could not start runtime for card art downloads: {error}"));
            return HashMap::new();
        }
    };
    runtime.block_on(async {
        let client = match reqwest::Client::builder()
            .user_agent("AgentKnightsManga/0.1 (+https://agentknights.btarr.xyz)")
            .timeout(Duration::from_secs(60))
            .build()
        {
            Ok(client) => client,
            Err(error) => {
                warnings.push(format!("could not build HTTP client for card art downloads: {error}"));
                return HashMap::new();
            }
        };
        let mut assets = HashMap::new();
        for (index, download) in downloads.iter().enumerate() {
            match fetch_card_art(&client, &download.uri).await {
                Ok(asset) => {
                    assets.insert(download.uri.clone(), asset);
                }
                Err(error) => warnings.push(format!(
                    "could not download card art for {} ({}): {error:#}",
                    download.card_name, download.uri
                )),
            }
            if index + 1 < downloads.len() {
                tokio::time::sleep(CARD_ART_GAP).await;
            }
        }
        assets
    })
}

async fn fetch_card_art(client: &reqwest::Client, uri: &str) -> Result<ImageAttachment> {
    let response = client.get(uri).send().await.context("request card art")?;
    let response = response.error_for_status().context("card art HTTP status")?;
    let bytes = response.bytes().await.context("read card art body")?.to_vec();
    if bytes.is_empty() {
        bail!("empty card art response");
    }
    let Some(mime_type) = sniff_image_mime(&bytes) else {
        bail!("card art response is not a supported image");
    };
    Ok(ImageAttachment {
        mime_type: mime_type.to_owned(),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use std::{
        io::Cursor,
        sync::{
            Mutex,
            atomic::{AtomicU64, Ordering},
        },
    };

    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};

    use super::*;
    use crate::google_image::GeneratedImage;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("agent-knights-artgen-{label}-{}-{id}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path { &self.0 }
    }

    impl Drop for TempDir {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    struct FakeImageGenerator {
        model: String,
        requests: Mutex<Vec<ImageRequest>>,
        calls: AtomicU64,
    }

    impl FakeImageGenerator {
        fn new(model: &str) -> Self {
            Self {
                model: model.to_owned(),
                requests: Mutex::new(Vec::new()),
                calls: AtomicU64::new(0),
            }
        }

        fn requests(&self) -> Vec<ImageRequest> { self.requests.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone() }

        fn call_count(&self) -> u64 { self.calls.load(Ordering::Relaxed) }
    }

    impl ImageGenerator for FakeImageGenerator {
        fn provider(&self) -> &str { "fake" }

        fn model(&self) -> &str { &self.model }

        fn generate(&self, request: &ImageRequest) -> Result<GeneratedImage> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            self.requests
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(request.clone());
            let image = RgbImage::from_pixel(4, 4, Rgb([210, 40, 50]));
            let mut cursor = Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(image)
                .write_to(&mut cursor, ImageFormat::Png)
                .unwrap();
            Ok(GeneratedImage {
                mime_type: "image/png".to_owned(),
                bytes: cursor.into_inner(),
                model: self.model.clone(),
            })
        }
    }

    fn fixture() -> (ArtBible, PanelPrompts) {
        let art_bible = ArtBible {
            schema: "ak.art_bible.v1".to_owned(),
            game_id: "game-test".to_owned(),
            style: "black-and-white manga screentone".to_owned(),
            palette: vec!["ink black".to_owned(), "paper white".to_owned()],
            characters: vec![
                CharacterBible {
                    seat: 0,
                    player_name: "Warlord".to_owned(),
                    design: "warlord in crimson".to_owned(),
                    palette: vec!["crimson accent".to_owned()],
                    motifs: vec!["Kaalia of the Vast".to_owned()],
                },
                CharacterBible {
                    seat: 1,
                    player_name: "Broker".to_owned(),
                    design: "broker in gold".to_owned(),
                    palette: vec!["cobalt accent".to_owned()],
                    motifs: vec!["Shilgengar, Sire of Famine".to_owned()],
                },
            ],
            card_references: Vec::new(),
        };
        let prompts = PanelPrompts {
            schema: "ak.panel_prompts.v1".to_owned(),
            game_id: "game-test".to_owned(),
            style: "black-and-white manga screentone".to_owned(),
            panels: vec![
                PanelPrompt {
                    panel_id: "p-1-1".to_owned(),
                    positive: "Setting: arena. Warlord attacks.".to_owned(),
                    negative: "text, speech bubbles".to_owned(),
                    seed: 11,
                    aspect_ratio: "3:2".to_owned(),
                    references: vec![PanelReference::Seat {
                        seat: 0,
                        player_name: "Warlord".to_owned(),
                    }],
                    prompt_hash: "hash-1".to_owned(),
                },
                PanelPrompt {
                    panel_id: "p-1-2".to_owned(),
                    positive: "Setting: throne room. Broker smiles.".to_owned(),
                    negative: "text, speech bubbles".to_owned(),
                    seed: 12,
                    aspect_ratio: "4:5".to_owned(),
                    references: vec![PanelReference::Seat {
                        seat: 1,
                        player_name: "Broker".to_owned(),
                    }],
                    prompt_hash: "hash-2".to_owned(),
                },
            ],
        };
        (art_bible, prompts)
    }

    #[test]
    fn generates_reference_sheets_and_panels_with_style_and_character_conditioning() {
        let dir = TempDir::new("gen");
        let (bible, prompts) = fixture();
        let generator = FakeImageGenerator::new("fake-model");
        let options = ModelArtOptions {
            out_dir: dir.path().to_path_buf(),
            force: false,
            parallel: 2,
        };

        let output = generate_manga_art(&bible, &prompts, &generator, &options).unwrap();
        assert_eq!(output.stats.generated_references, 3);
        assert_eq!(output.stats.generated_panels, 2);
        assert_eq!(output.stats.reused_references, 0);
        assert_eq!(output.stats.reused_panels, 0);
        assert_eq!(output.panel_images.backend, "fake:fake-model");
        assert!(output.warnings.is_empty());

        let reference_ids = output
            .reference_set
            .images
            .iter()
            .map(|image| image.reference_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(reference_ids, vec!["style", "character-seat-0", "character-seat-1"]);
        for reference in &output.reference_set.images {
            let relative = reference.image_path.as_deref().unwrap();
            let path = dir.path().join(relative);
            assert!(path.is_file(), "missing {relative}");
            assert_eq!(reference.model.as_deref(), Some("fake-model"));
            let bytes = fs::read(&path).unwrap();
            assert!(to_monochrome_if_needed(&bytes).unwrap().is_none(), "{relative} kept color");
        }
        for panel in &output.panel_images.panels {
            let path = dir.path().join(&panel.image_path);
            assert!(path.is_file());
            assert_eq!(panel.model.as_deref(), Some("fake-model"));
            let bytes = fs::read(&path).unwrap();
            assert!(
                to_monochrome_if_needed(&bytes).unwrap().is_none(),
                "{} kept color",
                panel.panel_id
            );
        }

        let requests = generator.requests();
        assert_eq!(requests.len(), 5);
        let panel_requests = requests.iter().filter(|request| request.seed.is_some()).collect::<Vec<_>>();
        assert_eq!(panel_requests.len(), 2);
        for request in &panel_requests {
            assert_eq!(request.reference_images.len(), 2);
            assert!(request.prompt.contains("Attached reference images in order"));
            assert!(request.prompt.contains("manga style sheet"));
            assert!(request.prompt.contains("Avoid/negative: text, speech bubbles"));
        }
        let wide = panel_requests.iter().find(|request| request.aspect_ratio == "3:2").unwrap();
        assert!(wide.prompt.contains("character reference sheet for Warlord"));
        assert_eq!(wide.seed, Some(11));
        let tall = panel_requests.iter().find(|request| request.aspect_ratio == "4:5").unwrap();
        assert!(tall.prompt.contains("character reference sheet for Broker"));

        let first_panel = &output.panel_images.panels[0];
        assert_eq!(first_panel.reference_ids, vec!["style", "character-seat-0"]);
        assert_eq!(first_panel.seed, Some(11));
        assert_eq!(first_panel.prompt_hash, "hash-1");

        let round_trip: ArtReferenceSet =
            serde_json::from_str(&fs::read_to_string(dir.path().join(ART_REFERENCES_FILE)).unwrap()).unwrap();
        assert_eq!(round_trip.images.len(), 3);
        let panel_round_trip: PanelImages =
            serde_json::from_str(&fs::read_to_string(dir.path().join(PANEL_IMAGES_FILE)).unwrap()).unwrap();
        assert_eq!(panel_round_trip.panels.len(), 2);
    }

    #[test]
    fn reuses_cached_outputs_and_regenerates_only_changed_panels() {
        let dir = TempDir::new("cache");
        let (bible, prompts) = fixture();
        let generator = FakeImageGenerator::new("fake-model");
        let options = ModelArtOptions {
            out_dir: dir.path().to_path_buf(),
            force: false,
            parallel: 2,
        };

        let first = generate_manga_art(&bible, &prompts, &generator, &options).unwrap();
        assert_eq!(generator.call_count(), 5);
        let second = generate_manga_art(&bible, &prompts, &generator, &options).unwrap();
        assert_eq!(generator.call_count(), 5);
        assert_eq!(second.stats.reused_references, 3);
        assert_eq!(second.stats.reused_panels, 2);
        assert_eq!(second.reference_set, first.reference_set);
        assert_eq!(second.panel_images, first.panel_images);

        let forced = ModelArtOptions {
            out_dir: dir.path().to_path_buf(),
            force: true,
            parallel: 2,
        };
        let third = generate_manga_art(&bible, &prompts, &generator, &forced).unwrap();
        assert_eq!(generator.call_count(), 10);
        assert_eq!(third.stats.generated_references, 3);
        assert_eq!(third.stats.generated_panels, 2);

        let mut changed = prompts.clone();
        changed.panels[0].prompt_hash = "hash-changed".to_owned();
        let fourth = generate_manga_art(&bible, &changed, &generator, &options).unwrap();
        assert_eq!(generator.call_count(), 11);
        assert_eq!(fourth.stats.generated_panels, 1);
        assert_eq!(fourth.stats.reused_panels, 1);
        assert_eq!(fourth.stats.reused_references, 3);
        assert_eq!(fourth.panel_images.panels[0].prompt_hash, "hash-changed");
    }

    #[test]
    fn panel_card_refs_prefer_art_crop_per_card() {
        let prompt = PanelPrompt {
            panel_id: "p-1-1".to_owned(),
            positive: "prompt".to_owned(),
            negative: String::new(),
            seed: 1,
            aspect_ratio: "1:1".to_owned(),
            references: vec![
                PanelReference::Card {
                    card: "Lightning Bolt".to_owned(),
                },
                PanelReference::CardRef {
                    set: "ecl".to_owned(),
                    collector_number: "1".to_owned(),
                    in_universe: true,
                },
                PanelReference::CardArt {
                    uri: "https://art.example/bolt.jpg".to_owned(),
                },
                PanelReference::CardImage {
                    uri: "https://img.example/bolt.jpg".to_owned(),
                },
                PanelReference::Card {
                    card: "Sol Ring".to_owned(),
                },
                PanelReference::CardImage {
                    uri: "https://img.example/ring.jpg".to_owned(),
                },
            ],
            prompt_hash: "hash".to_owned(),
        };
        assert_eq!(
            panel_card_art_refs(&prompt),
            vec![
                ("Lightning Bolt".to_owned(), "https://art.example/bolt.jpg".to_owned()),
                ("Sol Ring".to_owned(), "https://img.example/ring.jpg".to_owned()),
            ]
        );
    }

    #[test]
    fn reference_prompts_are_visual_only_and_include_actual_card_art_sources() {
        let mut bible = fixture().0;
        let commander = CardArtReference {
            name: "Kaalia of the Vast".to_owned(),
            oracle_id: Some("oracle-kaalia".to_owned()),
            set: "ecl".to_owned(),
            set_name: "Eclipsed".to_owned(),
            collector_number: Some("7".to_owned()),
            released_at: None,
            artist: Some("Test Artist".to_owned()),
            mana_cost: Some("{2}{R}{W}{B}".to_owned()),
            type_line: Some("Legendary Creature — Human Cleric".to_owned()),
            color_identity: vec!["B".to_owned(), "R".to_owned(), "W".to_owned()],
            image_uri_normal: Some("https://img.example/kaalia-normal.jpg".to_owned()),
            image_uri_art_crop: Some("https://art.example/kaalia-art.jpg".to_owned()),
            in_universe: true,
        };
        bible.card_references = vec![commander.clone()];
        let specs = build_reference_specs(&bible, "fake-model");
        assert_eq!(specs.len(), 3);
        assert_eq!(specs[0].attachments.len(), 1);
        assert_eq!(specs[0].attachments[0].uri, "https://art.example/kaalia-art.jpg");
        assert!(
            specs[0]
                .source_refs
                .iter()
                .any(|reference| reference == "card:Kaalia of the Vast")
        );
        assert!(
            specs[0]
                .source_refs
                .iter()
                .any(|reference| reference.starts_with("card_art:https://"))
        );
        assert!(specs[1].source_refs.iter().any(|reference| reference == "seat:0:Warlord"));
        assert!(specs[1].prompt.contains("black-and-white manga character reference sheet"));
        assert!(!specs[1].prompt.contains("speech bubbles"));
        let composed = compose_reference_prompt(&specs[1], &["in-universe card art for Kaalia of the Vast".to_owned()]);
        assert!(composed.contains("Attached reference images in order: [1] in-universe card art for Kaalia of the Vast."));
        assert!(composed.contains("Avoid/negative: text, labels, speech bubbles"));
    }

    #[test]
    fn sanitize_id_produces_safe_file_slugs() {
        assert_eq!(sanitize_id("Kaalia of the Vast"), "kaalia-of-the-vast");
        assert_eq!(sanitize_id("p-1-2"), "p-1-2");
        assert_eq!(sanitize_id("  ???  "), "");
        let mut used = HashSet::new();
        assert_eq!(unique_card_reference_id("Lightning Bolt", &mut used), "card-lightning-bolt");
        assert_eq!(unique_card_reference_id("Lightning Bolt", &mut used), "card-lightning-bolt-2");
        assert_eq!(unique_card_reference_id("???", &mut used), "card-art");
    }

    #[test]
    fn parallel_map_preserves_order() {
        let jobs = vec![1, 2, 3, 4, 5];
        let results = parallel_map(jobs, 3, |value| Ok(value * 2)).unwrap();
        assert_eq!(results, vec![2, 4, 6, 8, 10]);
        assert!(parallel_map(vec![1, 2], 2, |value| if *value == 2 { bail!("boom") } else { Ok(*value) }).is_err());
        assert_eq!(parallel_map(Vec::<u8>::new(), 3, |_| Ok(1_u8)).unwrap(), Vec::<u8>::new());
    }
}
