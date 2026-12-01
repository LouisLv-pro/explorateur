//! Aperçu d'un document Word (`.docx`, `.doc`) : Quick Look de macOS, rendu mis en cache sur
//! disque, sans repli (spec `apercu-docx.md`).

use std::fmt::Write;
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::quick_look::{self, HTML_NAME};
use crate::{AppError, Result};

/// Largeur de page par défaut (A4 en points), en px CSS.
const DEFAULT_WIDTH: u32 = 595;
/// Premier palier de zoom et pas, en centièmes (0,50 puis +0,05 jusqu'à 1,50).
const FIRST_STEP: u32 = 50;
const STEP: u32 = 5;
const STEPS: u32 = 21;
/// Marges autour de la page (16 px de chaque côté).
const MARGINS: u32 = 32;

/// Rendu d'un document : `html` est le chemin absolu du `Preview.html` à afficher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
pub struct DocumentRender {
    pub html: String,
}

/// Rend `path` dans `cache_dir/documents/<clé>/`, ou rend l'entrée déjà présente pour cette
/// révision du fichier. Quick Look ne produit rien : `AppError::Unreadable`.
pub fn render_document(path: &Path, cache_dir: &Path) -> Result<DocumentRender> {
    // La feuille entre dans la clé : la modifier rend à nouveau les documents déjà vus.
    let renderer = sheet(DEFAULT_WIDTH);
    quick_look::render_cached(path, cache_dir, "documents", &renderer, build, read_entry)
}

fn build(path: &Path, cache_dir: &Path, tmp: &Path) -> Result<()> {
    let ql_dir = quick_look::run(path, cache_dir).ok_or(AppError::Unreadable)?;
    let tmp_name = tmp.to_string_lossy();
    let io = |e: std::io::Error| AppError::from_io(&e, &tmp_name);
    let html_path = quick_look::move_into(&ql_dir, tmp).map_err(io)?;
    let html = fs::read_to_string(&html_path).map_err(io)?;
    let out = quick_look::inject(&html, &sheet(page_width(&html)));
    fs::write(&html_path, out).map_err(io)
}

fn read_entry(entry: &Path) -> Option<DocumentRender> {
    let html = entry.join(HTML_NAME);
    html.is_file().then(|| DocumentRender {
        html: html.to_string_lossy().into_owned(),
    })
}

/// Balise `<style>` : fond de page transparent, page blanche centrée (règles `!important`, car
/// Quick Look pose les siennes avec des classes triplées), et un `zoom` sur `body` par palier
/// de `@media (min-width)`. Le palier `z` s'applique dès que `z × (largeur + 32)` px sont
/// disponibles ; en dessous du premier, le zoom reste à 0,5.
/// `color-scheme: light dark` sur la racine : sinon, dans une `iframe` d'une page sombre,
/// WebKit peint le fond du document en blanc malgré `transparent`. La marge de `body` est
/// annulée (Quick Look ne retire que la gauche, ce qui décentrait la page).
pub fn sheet(page_width: u32) -> String {
    let mut css = String::from(
        "<style>html{color-scheme:light dark}\
         html,body{background:transparent!important}body{margin:0!important}\
         body>div:first-of-type{background:#fff!important;color-scheme:light!important;\
         margin:16px auto!important;box-shadow:0 1px 4px rgba(0,0,0,.2)!important}\
         body{zoom:0.5}",
    );
    for i in 0..STEPS {
        let z = FIRST_STEP + i * STEP;
        let min_width = (z * (page_width + MARGINS)).div_ceil(100);
        let _ = write!(
            css,
            "@media (min-width:{min_width}px){{body{{zoom:{}.{:02}}}}}",
            z / 100,
            z % 100
        );
    }
    css.push_str("</style>");
    css
}

/// Largeur de page : `width=` du `<meta name="viewport">` de Quick Look ; 595 si absente ou
/// illisible.
pub fn page_width(html: &str) -> u32 {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("<meta") {
        let start = from + i;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let tag = &lower[start..end];
        if tag.contains("name=\"viewport\"") || tag.contains("name='viewport'") {
            return tag
                .find("width=")
                .map(|w| {
                    tag[w + "width=".len()..]
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect::<String>()
                })
                .and_then(|d| d.parse().ok())
                .filter(|w| *w > 0)
                .unwrap_or(DEFAULT_WIDTH);
        }
        from = end;
    }
    DEFAULT_WIDTH
}
