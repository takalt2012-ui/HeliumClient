//! What "Use an existing Minecraft folder" does with the folder the player picked.
//!
//! The picker is a folder picker (it shows folders only: that is what a folder dialog is). The
//! trouble was what happened next: whatever was picked was saved as the Minecraft folder, so
//! picking the folder that holds `.minecraft` (`%APPDATA%`), or `versions` inside it, saved a
//! folder with no game files in it and Prepare found nothing, with no word on why.
use std::path::{Path, PathBuf};

/// Why a picked folder can't be the Minecraft folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// It is not a folder that can be read (gone, or a file).
    Unreadable,
    /// It holds no `versions`, `assets` or `libraries`, and has no `.minecraft` inside.
    NotMinecraft,
}

/// The names that make a folder a game folder.
const MARKERS: [&str; 3] = ["versions", "assets", "libraries"];

fn is_game_folder(dir: &Path) -> bool {
    MARKERS.iter().any(|name| dir.join(name).is_dir())
}

fn named(dir: &Path, name: &str) -> bool {
    dir.file_name()
        .is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(name))
}

/// The Minecraft folder a pick means: the folder itself when it holds game files; the folder
/// above it when a game folder's own `versions`, `assets` or `libraries` was picked; its
/// `.minecraft` when that is what the pick holds; an empty `.minecraft` as it is.
pub fn resolve(chosen: &Path) -> Result<PathBuf, Problem> {
    if !chosen.is_dir() {
        return Err(Problem::Unreadable);
    }
    if is_game_folder(chosen) {
        return Ok(chosen.to_path_buf());
    }
    if MARKERS.iter().any(|name| named(chosen, name)) {
        // The folder above counts only for what is beside the pick: the pick itself is why
        // `parent/versions` exists.
        let beside = |parent: &Path| {
            named(parent, ".minecraft")
                || MARKERS
                    .iter()
                    .any(|name| !named(chosen, name) && parent.join(name).is_dir())
        };
        if let Some(parent) = chosen.parent().filter(|p| beside(p)) {
            return Ok(parent.to_path_buf());
        }
    }
    let inner = chosen.join(".minecraft");
    if inner.is_dir() {
        return Ok(inner);
    }
    if named(chosen, ".minecraft") {
        return Ok(chosen.to_path_buf());
    }
    Err(Problem::NotMinecraft)
}

/// Why a picked JAR can't be used as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JarProblem {
    /// Not a readable `.jar` file (wrong extension, gone, or not a ZIP inside).
    NotAJar,
    /// The JAR is not a whole installation: what is missing (`libraries`, `assets`, the version's
    /// `.json`) and the version the JAR is for (its file name without `.jar`).
    Incomplete {
        version: String,
        missing: Vec<&'static str>,
    },
}

/// The Minecraft folder a picked JAR belongs to and is complete in: a JAR in
/// `versions/<name>/` belongs to the folder above `versions`, and a JAR lying in a game folder
/// belongs to that folder. The folder must also hold the version's `.json`, `libraries` and
/// `assets`; if not, [`JarProblem::Incomplete`] says which are missing. A JAR on its own (in
/// Downloads, say) lacks all of them: they are only downloaded for an owner.
pub fn from_jar(jar: &Path) -> Result<PathBuf, JarProblem> {
    use std::io::Read;
    let is_jar = jar
        .extension()
        .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("jar"));
    let mut magic = [0u8; 4];
    let zip = is_jar
        && std::fs::File::open(jar)
            .and_then(|mut f| f.read_exact(&mut magic))
            .is_ok()
        && magic == *b"PK\x03\x04";
    if !zip {
        return Err(JarProblem::NotAJar);
    }
    let version = jar
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = jar.parent().ok_or(JarProblem::NotAJar)?;
    let in_versions = folder.parent().filter(|v| named(v, "versions"));
    let game = match in_versions.and_then(Path::parent).filter(|g| g.is_dir()) {
        Some(game) => Some(game),
        None => Some(folder).filter(|f| is_game_folder(f)),
    };
    let mut missing = Vec::new();
    match game {
        Some(game) => {
            if !game
                .join("versions")
                .join(&version)
                .join(format!("{version}.json"))
                .is_file()
            {
                missing.push("the version's .json file (versions/<version>/<version>.json)");
            }
            if !game.join("libraries").is_dir() {
                missing.push("the libraries folder");
            }
            if !game.join("assets").is_dir() {
                missing.push("the assets folder");
            }
            if missing.is_empty() {
                return Ok(game.to_path_buf());
            }
        }
        None => missing.extend([
            "the version's .json file",
            "the libraries folder",
            "the assets folder",
        ]),
    }
    Err(JarProblem::Incomplete { version, missing })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(root: &Path, names: &[&str]) {
        std::fs::create_dir_all(root).unwrap();
        for name in names {
            std::fs::create_dir_all(root.join(name)).unwrap();
        }
    }

    #[test]
    fn a_game_folder_is_kept_and_the_folder_around_or_inside_it_finds_it() {
        let tmp = tempfile::tempdir().unwrap();
        let roaming = tmp.path().join("Roaming");
        let game = roaming.join(".minecraft");
        dirs(&game, &["versions", "assets"]);
        // The game folder itself.
        assert_eq!(resolve(&game), Ok(game.clone()));
        // The folder that holds it (what %APPDATA% is).
        assert_eq!(resolve(&roaming), Ok(game.clone()));
        // Its versions folder, picked by mistake.
        assert_eq!(resolve(&game.join("versions")), Ok(game.clone()));
        // Another launcher's folder, with the folders under any name.
        let other = tmp.path().join("prism");
        dirs(&other, &["libraries"]);
        assert_eq!(resolve(&other), Ok(other.clone()));
    }

    #[test]
    fn a_fresh_minecraft_folder_is_accepted_but_other_folders_and_files_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let fresh = tmp.path().join(".Minecraft");
        dirs(&fresh, &[]);
        assert_eq!(resolve(&fresh), Ok(fresh.clone()));
        let documents = tmp.path().join("Documents");
        dirs(&documents, &["notes"]);
        assert_eq!(resolve(&documents), Err(Problem::NotMinecraft));
        // A versions folder with nothing of a game folder beside it is no help either.
        let loose = tmp.path().join("loose").join("versions");
        dirs(&loose, &[]);
        assert_eq!(resolve(&loose), Err(Problem::NotMinecraft));
        // With the game's other folders beside it, it is the game folder's.
        let split = tmp.path().join("split");
        dirs(&split, &["versions", "libraries"]);
        assert_eq!(resolve(&split.join("versions")), Ok(split.clone()));
        let file = tmp.path().join("client.jar");
        std::fs::write(&file, b"PK").unwrap();
        assert_eq!(resolve(&file), Err(Problem::Unreadable));
        assert_eq!(resolve(&tmp.path().join("gone")), Err(Problem::Unreadable));
    }

    #[test]
    fn a_jar_leads_to_its_complete_game_folder_and_otherwise_says_what_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join(".minecraft");
        dirs(&game, &["versions/26.4", "libraries"]);
        let jar = game.join("versions/26.4/26.4.jar");
        std::fs::write(&jar, b"PK\x03\x04rest").unwrap();
        // Libraries are there; the version json and assets are not.
        let Err(JarProblem::Incomplete { version, missing }) = from_jar(&jar) else {
            panic!("expected Incomplete")
        };
        assert_eq!(version, "26.4");
        assert_eq!(missing.len(), 2);
        assert!(missing[0].contains(".json") && missing[1].contains("assets"));
        // Complete.
        std::fs::write(game.join("versions/26.4/26.4.json"), b"{}").unwrap();
        dirs(&game, &["assets"]);
        assert_eq!(from_jar(&jar), Ok(game.clone()));
        // A JAR in Downloads has no game folder: all three are missing.
        let downloads = tmp.path().join("Downloads");
        dirs(&downloads, &[]);
        let alone = downloads.join("26.4.jar");
        std::fs::write(&alone, b"PK\x03\x04").unwrap();
        let Err(JarProblem::Incomplete { missing, .. }) = from_jar(&alone) else {
            panic!("expected Incomplete")
        };
        assert_eq!(missing.len(), 3);
        // Not a ZIP, wrong extension, missing.
        let page = downloads.join("page.jar");
        std::fs::write(&page, b"<html>").unwrap();
        assert_eq!(from_jar(&page), Err(JarProblem::NotAJar));
        let text = downloads.join("a.txt");
        std::fs::write(&text, b"PK\x03\x04").unwrap();
        assert_eq!(from_jar(&text), Err(JarProblem::NotAJar));
        assert_eq!(
            from_jar(&downloads.join("none.jar")),
            Err(JarProblem::NotAJar)
        );
    }
}
