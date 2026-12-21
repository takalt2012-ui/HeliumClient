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
}
