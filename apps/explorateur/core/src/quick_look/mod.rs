//! Code commun aux aperçus rendus par Quick Look (présentations et documents) : appel à
//! `qlmanage` et cache disque (clé, entrée, publication atomique, purge).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use crate::preview::revision_of;
use crate::process::run_with_timeout;
use crate::{AppError, Result};

const QLMANAGE: &str = "/usr/bin/qlmanage";
/// Délai total de Quick Look : 15 s au plus, en deux essais (voir [`run`]).
const FIRST_TRY_TIMEOUT: Duration = Duration::from_secs(5);
const SECOND_TRY_TIMEOUT: Duration = Duration::from_secs(10);
/// Nombre d'entrées gardées dans chaque cache (les plus anciennes sont supprimées au-delà).
const MAX_ENTRIES: usize = 30;
pub(crate) const HTML_NAME: &str = "Preview.html";

/// Rend `path` dans `cache_dir/<subdir>/<clé>/`, ou rend l'entrée déjà présente pour cette
/// révision du fichier (sa date est alors rafraîchie, ce qui la protège de la purge).
/// `renderer` est l'empreinte du rendu (feuille injectée, version du moteur) : elle entre dans
/// la clé, donc un rendu modifié ne réutilise pas les entrées faites avant (purgées ensuite
/// comme les autres). `build(path, cache_dir, tmp)` remplit `tmp` (qui n'existe pas encore) ;
/// `read(entry)` rend le rendu d'une entrée complète, ou `None`.
pub(crate) fn render_cached<T>(
    path: &Path,
    cache_dir: &Path,
    subdir: &str,
    renderer: &str,
    build: impl FnOnce(&Path, &Path, &Path) -> Result<()>,
    read: impl Fn(&Path) -> Option<T>,
) -> Result<T> {
    let shown = path.to_string_lossy();
    let meta = fs::metadata(path).map_err(|e| AppError::from_io(&e, &shown))?;
    if meta.is_dir() {
        return Err(AppError::NotAFile(shown.into_owned()));
    }
    let cache_dir = std::path::absolute(cache_dir)
        .map_err(|e| AppError::from_io(&e, &cache_dir.to_string_lossy()))?;
    let root = cache_dir.join(subdir);
    let key = cache_key(&[&shown, &revision_of(&meta), renderer]);
    let entry = root.join(&key);

    if let Some(hit) = read(&entry) {
        touch(&entry);
        return Ok(hit);
    }
    // Une entrée incomplète est un reste : on la remplace.
    if entry.exists() {
        let _ = fs::remove_dir_all(&entry);
    }

    fs::create_dir_all(&root).map_err(|e| AppError::from_io(&e, &root.to_string_lossy()))?;
    let tmp = root.join(format!("{key}.tmp-{}", uuid::Uuid::new_v4()));
    if let Err(e) = build(path, &cache_dir, &tmp) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    touch(&tmp);
    // Publication atomique : le renommage échoue si une entrée complète existe déjà (rendu
    // simultané du même fichier). On garde alors celle-là.
    let published = match fs::rename(&tmp, &entry) {
        Ok(()) => read(&entry),
        Err(_) => {
            let _ = fs::remove_dir_all(&tmp);
            read(&entry)
        }
    };
    let render =
        published.ok_or_else(|| AppError::Io(format!("{}: entrée de cache", entry.display())))?;
    evict(&root, &entry);
    Ok(render)
}

/// Lance Quick Look sur `path` dans un dossier de travail du cache. Rend le dossier
/// `*.qlpreview` qui contient `Preview.html`, ou `None` (rien produit, délai dépassé,
/// `qlmanage` absent). Le code de sortie ne compte pas : `qlmanage` rend 0 même en échec.
///
/// `qlmanage` reste parfois bloqué sans rien produire (il attend en vain la réponse du service
/// Quick Look, observé sur un fichier valide, environ une fois sur cent). Un rendu normal prend
/// moins d'une seconde : après 5 s sans réponse, on le tue et on réessaie une fois (10 s).
pub(crate) fn run(path: &Path, cache_dir: &Path) -> Option<PathBuf> {
    if !Path::new(QLMANAGE).exists() {
        return None;
    }
    let work = cache_dir.join(format!("ql-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&work).ok()?;
    let found = [FIRST_TRY_TIMEOUT, SECOND_TRY_TIMEOUT]
        .into_iter()
        .find_map(|timeout| attempt(path, &work, timeout))
        .flatten();
    if found.is_none() {
        let _ = fs::remove_dir_all(&work);
    }
    found
}

/// Un essai : `None` si le délai est dépassé (on peut réessayer), `Some(None)` si Quick Look
/// n'a rien produit (inutile de réessayer), `Some(Some(dossier))` sinon.
fn attempt(path: &Path, work: &Path, timeout: Duration) -> Option<Option<PathBuf>> {
    let mut cmd = Command::new(QLMANAGE);
    cmd.args(["-p", "-o"])
        .arg(work)
        .arg(path)
        .stdin(Stdio::null());
    match run_with_timeout(cmd, None, timeout) {
        Ok(Some(_)) => Some(qlpreview_in(work)),
        Ok(None) => None,
        Err(_) => Some(None),
    }
}

/// Fait du dossier `ql_dir` (rendu de [`run`]) l'entrée `tmp`, et supprime son dossier de
/// travail. Rend le chemin du `Preview.html` de l'entrée.
pub(crate) fn move_into(ql_dir: &Path, tmp: &Path) -> std::io::Result<PathBuf> {
    let moved = fs::rename(ql_dir, tmp);
    if let Some(work) = ql_dir.parent() {
        let _ = fs::remove_dir_all(work);
    }
    moved?;
    Ok(tmp.join(HTML_NAME))
}

fn qlpreview_in(work: &Path) -> Option<PathBuf> {
    fs::read_dir(work)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "qlpreview") && p.join(HTML_NAME).is_file())
}

/// Insère `sheet` en fin de `<head>` ; sans `</head>`, au tout début du document.
pub(crate) fn inject(html: &str, sheet: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let at = lower.find("</head>").unwrap_or(0);
    let mut out = String::with_capacity(html.len() + sheet.len());
    out.push_str(&html[..at]);
    out.push_str(sheet);
    out.push_str(&html[at..]);
    out
}

/// Met la date de modification du dossier à maintenant (ordre de la purge).
pub(crate) fn touch(dir: &Path) {
    if let Ok(f) = fs::File::open(dir) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Garde `MAX_ENTRIES` entrées au plus, `keep` comprise : supprime les plus anciennes (date de
/// modification). Seuls les dossiers à nom de clé (16 chiffres hexadécimaux) sont comptés : un
/// rendu en cours (`<clé>.tmp-…`) n'est jamais touché.
fn evict(root: &Path, keep: &Path) {
    let Ok(read) = fs::read_dir(root) else {
        return;
    };
    let mut others: Vec<(SystemTime, PathBuf)> = read
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_key = name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit());
            let modified = e.metadata().ok()?.modified().ok()?;
            (is_key && e.path() != keep && e.path().is_dir()).then(|| (modified, e.path()))
        })
        .collect();
    others.sort();
    let excess = others.len().saturating_sub(MAX_ENTRIES - 1);
    for (_, dir) in others.into_iter().take(excess) {
        let _ = fs::remove_dir_all(dir);
    }
}

/// Clé de cache : hachage FNV-1a 64 bits des champs (chemin, révision, empreinte du rendu), en
/// 16 chiffres hexadécimaux. Stable d'un lancement à l'autre (`DefaultHasher` ne le garantit
/// pas).
fn cache_key(fields: &[&str]) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = OFFSET;
    // L'octet 0xFF sépare les champs : il n'apparaît jamais dans de l'UTF-8.
    for b in fields.iter().flat_map(|f| f.bytes().chain([0xFF])) {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Dossier de travail propre au test, supprimé à la fin.
    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn tmp() -> Tmp {
        let dir = std::env::temp_dir().join(format!("core-ql-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        Tmp(dir)
    }

    /// Rend `file` avec l'empreinte `renderer` ; `builds` compte les rendus effectivement faits.
    fn render(file: &Path, cache: &Path, renderer: &str, builds: &Cell<u32>) -> PathBuf {
        render_cached(
            file,
            cache,
            "docs",
            renderer,
            |_, _, tmp| {
                builds.set(builds.get() + 1);
                fs::create_dir(tmp).unwrap();
                fs::write(tmp.join(HTML_NAME), renderer).unwrap();
                Ok(())
            },
            |entry| entry.join(HTML_NAME).is_file().then(|| entry.to_path_buf()),
        )
        .unwrap()
    }

    // Attrape : une feuille ou un moteur modifié qui garde les entrées rendues avec l'ancien
    // (le cache ne dépend que du chemin et de la révision du fichier).
    #[test]
    fn changing_the_renderer_renders_again_in_a_new_entry() {
        let dir = tmp();
        let file = dir.0.join("a.docx");
        fs::write(&file, "x").unwrap();
        let cache = dir.0.join("cache");
        let builds = Cell::new(0);

        let first = render(&file, &cache, "feuille v1", &builds);
        let second = render(&file, &cache, "feuille v2", &builds);

        assert_eq!(builds.get(), 2);
        assert_ne!(first, second);
        assert_eq!(
            fs::read_to_string(second.join(HTML_NAME)).unwrap(),
            "feuille v2"
        );
    }

    // Attrape : une empreinte instable (rendu relancé à chaque affichage).
    #[test]
    fn same_renderer_reuses_the_entry() {
        let dir = tmp();
        let file = dir.0.join("a.docx");
        fs::write(&file, "x").unwrap();
        let cache = dir.0.join("cache");
        let builds = Cell::new(0);

        let first = render(&file, &cache, "feuille v1", &builds);
        let again = render(&file, &cache, "feuille v1", &builds);

        assert_eq!(builds.get(), 1);
        assert_eq!(first, again);
    }
}
