//! Aperçu d'une présentation `.pptx` : Quick Look de macOS d'abord, repli simplifié en Rust,
//! rendu mis en cache sur disque (décision 0025, spec `apercu-pptx.md`).

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::quick_look::{self, HTML_NAME};
use crate::{AppError, Result};

mod sheet;
mod simplified;
mod slide;

pub use simplified::render_simplified;

const META_NAME: &str = "render.json";
/// Version du repli simplifié, dans l'empreinte du cache : à incrémenter quand son HTML change
/// (la feuille, elle, y entre telle quelle).
const SIMPLIFIED_VERSION: &str = "1";

/// Moteur qui a produit un rendu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum RenderEngine {
    QuickLook,
    Simplified,
}

/// Rendu d'une présentation : `html` est le chemin absolu du `Preview.html` à afficher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct PresentationRender {
    pub html: String,
    pub slides: u32,
    pub engine: RenderEngine,
}

/// Contenu de `render.json`, à côté du HTML : ce qu'on ne peut pas déduire du HTML seul.
#[derive(Serialize, Deserialize)]
struct Meta {
    slides: u32,
    engine: RenderEngine,
}

/// Rend `path` dans `cache_dir/presentations/<clé>/`, ou rend l'entrée déjà présente pour cette
/// révision du fichier (sa date est alors rafraîchie, ce qui la protège de la purge).
pub fn render_presentation(path: &Path, cache_dir: &Path) -> Result<PresentationRender> {
    let renderer = format!("{SIMPLIFIED_VERSION}{}", sheet::sheet(sheet::DEFAULT_WIDTH));
    quick_look::render_cached(
        path,
        cache_dir,
        "presentations",
        &renderer,
        build,
        read_entry,
    )
}

/// Produit le rendu complet dans `tmp` (qui n'existe pas encore) : Quick Look si possible,
/// sinon le repli. `render.json` est écrit en dernier.
fn build(path: &Path, cache_dir: &Path, tmp: &Path) -> Result<()> {
    let tmp_name = tmp.to_string_lossy();
    let io = |e: std::io::Error| AppError::from_io(&e, &tmp_name);

    let meta = if let Some(ql_dir) = quick_look::run(path, cache_dir) {
        // Le dossier de Quick Look devient l'entrée telle quelle.
        let html_path = quick_look::move_into(&ql_dir, tmp).map_err(io)?;
        let html = fs::read_to_string(&html_path).map_err(io)?;
        let width = sheet::quick_look_width(&html);
        let out = quick_look::inject(&html, &sheet::sheet(width));
        fs::write(&html_path, out).map_err(io)?;
        Meta {
            slides: u32::try_from(html.matches("class=\"slide\"").count()).unwrap_or(u32::MAX),
            engine: RenderEngine::QuickLook,
        }
    } else {
        fs::create_dir(tmp).map_err(io)?;
        Meta {
            slides: render_simplified(path, tmp)?,
            engine: RenderEngine::Simplified,
        }
    };
    let json = serde_json::to_vec(&meta).map_err(|e| AppError::Io(e.to_string()))?;
    fs::write(tmp.join(META_NAME), json).map_err(io)
}

/// Rendu d'une entrée complète (HTML et `render.json` lisibles), sinon `None`.
fn read_entry(entry: &Path) -> Option<PresentationRender> {
    let html = entry.join(HTML_NAME);
    if !html.is_file() {
        return None;
    }
    let meta: Meta = serde_json::from_slice(&fs::read(entry.join(META_NAME)).ok()?).ok()?;
    Some(PresentationRender {
        html: html.to_string_lossy().into_owned(),
        slides: meta.slides,
        engine: meta.engine,
    })
}
