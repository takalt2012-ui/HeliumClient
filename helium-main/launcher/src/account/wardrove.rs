//! Local Wardrobe library, shared with the desktop skin library (helium/party/skins.mjs).
use super::{helium_skin, Accounts};
use crate::{backend, i18n::tr, instances::read_capped};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    Classic,
    Slim,
    Cape,
}

impl Model {
    fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Slim => "slim",
            Self::Cape => "cape",
        }
    }

    pub fn slot(self) -> &'static str {
        if self == Self::Cape {
            "cape"
        } else {
            "skin"
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    name: String,
    model: Model,
    png: String,
}

#[derive(Deserialize, Serialize)]
struct Selection {
    id: String,
    model: Model,
}

pub struct Texture {
    pub id: String,
    pub name: String,
    pub model: Model,
    pub pixels: image::RgbaImage,
}

pub struct Library {
    pub items: Vec<Texture>,
    pub skipped: usize,
}

pub enum Change {
    Import(PathBuf, Model),
    Wear(String),
    Reset(Model),
    Remove(String),
    SetOfficialSkin(String),
    Capes(Option<String>),
}

fn root() -> PathBuf {
    backend::data_dir().join("helium-skins")
}

fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn texture_id(model: Model, png: &[u8]) -> String {
    format!(
        "{:x}",
        Sha256::new()
            .chain_update(model.name())
            .chain_update(png)
            .finalize()
    )
}

fn decode(png: &[u8], model: Model) -> Result<image::RgbaImage, String> {
    let invalid = match model {
        Model::Cape => tr("Choose a 64×32 PNG cape up to 64 KiB."),
        _ => tr("Choose a 64×64 or 64×32 PNG skin up to 64 KiB."),
    };
    if png.len() > 65536
        || png.get(16..20) != Some(&64u32.to_be_bytes())
        || !(png.get(20..24) == Some(&32u32.to_be_bytes())
            || (model != Model::Cape && png.get(20..24) == Some(&64u32.to_be_bytes())))
    {
        return Err(invalid.into());
    }
    image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map(|image| image.to_rgba8())
        .map_err(|_| invalid.into())
}

fn read(dir: &Path, id: &str) -> Result<(Texture, Vec<u8>), String> {
    let invalid = tr("The saved texture is invalid.");
    if !valid_id(id) {
        return Err(invalid.into());
    }
    let bytes =
        read_capped(&dir.join(format!("{id}.json")), 96 * 1024).map_err(|e| e.to_string())?;
    let saved: Saved = serde_json::from_slice(&bytes).map_err(|_| invalid)?;
    let png = STANDARD.decode(saved.png).map_err(|_| invalid)?;
    if texture_id(saved.model, &png) != id {
        return Err(invalid.into());
    }
    let pixels = decode(&png, saved.model)?;
    Ok((
        Texture {
            id: id.to_owned(),
            name: saved.name,
            model: saved.model,
            pixels,
        },
        png,
    ))
}

pub fn load() -> Result<Library, String> {
    load_from(&root())
}

fn load_from(dir: &Path) -> Result<Library, String> {
    let mut library = Library {
        items: Vec::new(),
        skipped: 0,
    };
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(library),
        Err(e) => return Err(e.to_string()),
    };
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        let Some(id) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_suffix(".json"))
            .filter(|s| valid_id(s))
        else {
            continue;
        };
        match read(dir, id) {
            Ok((texture, _)) => library.items.push(texture),
            Err(_) => library.skipped += 1,
        }
    }
    library
        .items
        .sort_by_cached_key(|item| item.name.to_lowercase());
    Ok(library)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn import(dir: &Path, path: &Path, model: Model) -> Result<(), String> {
    let png = read_capped(path, 65536).map_err(|_| tr("Choose a readable PNG up to 64 KiB."))?;
    decode(&png, model)?;
    let id = texture_id(model, &png);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .trim();
    let name = if stem.is_empty() { model.name() } else { stem }
        .chars()
        .take(64)
        .collect();
    let data = Saved {
        name,
        model,
        png: STANDARD.encode(png),
    };
    let json = serde_json::to_vec(&data).map_err(|e| e.to_string())?;
    atomic_write(&dir.join(format!("{id}.json")), &json).map_err(|e| e.to_string())
}

fn remove(dir: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err(tr("Unknown texture.").into());
    }
    let wearing = dir.join("wearing");
    if wearing.try_exists().map_err(|e| e.to_string())? {
        for player in fs::read_dir(wearing).map_err(|e| e.to_string())? {
            let player = player.map_err(|e| e.to_string())?;
            if !player.file_type().map_err(|e| e.to_string())?.is_dir() {
                continue;
            }
            for slot in ["skin", "cape"] {
                let path = player.path().join(slot);
                let bytes = match read_capped(&path, 1024) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    result => result.map_err(|e| e.to_string())?,
                };
                let choice: Selection =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                if choice.id == id {
                    return Err(tr(
                        "Reset this texture on the profile wearing it before removing it.",
                    )
                    .into());
                }
            }
        }
    }
    remove_if_present(&dir.join(format!("{id}.png"))).map_err(|e| e.to_string())?;
    remove_if_present(&dir.join(format!("{id}.json"))).map_err(|e| e.to_string())
}

fn change_local(dir: &Path, player: &str, change: Change) -> Result<(), String> {
    if player != "local" && (player.len() != 32 || !player.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(tr("Invalid player profile.").into());
    }
    // Serialize changes from multiple launcher windows, including the check before removing a texture.
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("library.lock"))
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let worn = dir.join("wearing").join(player);
    match change {
        Change::Import(path, model) => import(dir, &path, model),
        Change::Remove(id) => remove(dir, &id),
        Change::Reset(model) => {
            remove_if_present(&worn.join(model.slot())).map_err(|e| e.to_string())
        }
        Change::Wear(id) => {
            let (item, png) = read(dir, &id)?;
            atomic_write(&dir.join(format!("{id}.png")), &png).map_err(|e| e.to_string())?;
            let choice = Selection {
                id,
                model: item.model,
            };
            let json = serde_json::to_vec(&choice).map_err(|e| e.to_string())?;
            atomic_write(&worn.join(item.model.slot()), &json).map_err(|e| e.to_string())
        }
        Change::SetOfficialSkin(_) | Change::Capes(_) => {
            unreachable!("official changes use the Minecraft account service")
        }
    }
}

pub fn change(player: &str, change: Change) -> Result<Option<serde_json::Value>, String> {
    let accounts = Accounts::load();
    if accounts.playing().map_or("local", |a| a.uuid.as_str()) != player {
        return Err(tr("The selected player changed. Reopen Wardrobe.").into());
    }
    let dir = root();
    match change {
        Change::Capes(choice) => return helium_skin::capes(player, choice.as_deref()).map(Some),
        Change::SetOfficialSkin(id) => {
            let (item, png) = read(&dir, &id)?;
            helium_skin::apply_png(player, item.model.name(), &png)?;
        }
        local => change_local(&dir, player, local)?,
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wardrobe_uses_existing_library_and_keeps_profiles_and_slots_independent() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let file = dir.join("new.png");
        let player = "a".repeat(32);
        let mut ids = Vec::new();
        for (model, h) in [(Model::Slim, 64), (Model::Cape, 32)] {
            image::RgbaImage::new(64, h).save(&file).unwrap();
            let png = fs::read(&file).unwrap();
            let id = texture_id(model, &png);
            change_local(dir, "local", Change::Import(file.clone(), model)).unwrap();
            change_local(dir, &player, Change::Wear(id.clone())).unwrap();
            assert_eq!(fs::read(dir.join(format!("{id}.png"))).unwrap(), png);
            let slot = dir.join("wearing").join(&player).join(model.slot());
            assert_eq!(
                serde_json::from_slice::<Selection>(&fs::read(slot).unwrap())
                    .unwrap()
                    .id,
                id
            );
            ids.push(id);
        }
        fs::write(dir.join(format!("{}.json", "0".repeat(64))), b"bad").unwrap();
        let library = load_from(dir).unwrap();
        assert_eq!((library.items.len(), library.skipped), (2, 1));
        assert!(change_local(dir, "local", Change::Remove(ids[0].clone())).is_err());
        change_local(dir, &player, Change::Reset(Model::Slim)).unwrap();
        change_local(dir, "local", Change::Remove(ids[0].clone())).unwrap();
        assert!(dir.join("wearing").join(player).join("cape").exists());
        assert!(change_local(dir, "local", Change::Wear("../bad".into())).is_err());
        assert!(change_local(dir, "../bad", Change::Reset(Model::Cape)).is_err());
        image::RgbaImage::new(64, 64).save(&file).unwrap();
        assert!(change_local(dir, "local", Change::Import(file, Model::Cape)).is_err());
    }
}
