//! The Companion Mod download on the owner page, next to "Proceed with download".
//!
//! The button, its description, the file name and the link are built in (`default_config`), and
//! `companion-mod.json` in the launcher's data folder (`HELIUM_COMPANION_MOD_CONFIG` names another
//! file) replaces them, so they can be changed without a new launcher. With a `sha256` in it, a
//! file whose hash is not that one is never kept; without one the file is kept as it comes (a JAR
//! still has to be a JAR), and the launcher says it was not checked.
//!
//! `companion-mod.example.json` beside the launcher's sources is a ready example, and
//! `docs/companion-mod.md` says where the file goes and how to get the SHA-256.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// The configuration's file name, in the launcher's data folder.
pub const CONFIG_FILE: &str = "companion-mod.json";
/// The most a download may be, so a wrong link cannot fill the disk.
const MAX_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub button: String,
    #[serde(default)]
    pub description: String,
    pub file_name: String,
    pub url: String,
    /// The file's SHA-256, or empty for none (the download is then not checked against a hash).
    #[serde(default)]
    pub sha256: String,
}

/// What the button does without a `companion-mod.json`.
pub fn default_config() -> Config {
    Config {
        button: "Download Companion Mod".into(),
        description: "Downloads 26.4.jar to your Downloads folder.".into(),
        file_name: "26.4.jar".into(),
        url: "https://drive.google.com/uc?export=download&id=18QOtEET8Wwe1z48Hk1M7a6e42USXUwSm"
            .into(),
        sha256: String::new(),
    }
}

/// Reads and checks a configuration; the error says which field is wrong.
pub fn parse(json: &str) -> Result<Config, String> {
    let mut config: Config =
        serde_json::from_str(json).map_err(|e| format!("{CONFIG_FILE} is not valid: {e}"))?;
    config.button = config.button.trim().to_string();
    config.description = config.description.trim().to_string();
    config.url = config.url.trim().to_string();
    config.sha256 = config.sha256.trim().to_ascii_lowercase();
    if config.button.is_empty() {
        return Err("\"button\" is empty".into());
    }
    let name = &config.file_name;
    let plain = !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !plain || !name.to_ascii_lowercase().ends_with(".jar") {
        return Err(
            "\"file_name\" must be a plain name ending in .jar (letters, digits, . _ -)".into(),
        );
    }
    if !config.url.starts_with("https://") || config.url.contains(char::is_whitespace) {
        return Err("\"url\" must be an https:// link".into());
    }
    if !config.sha256.is_empty()
        && (config.sha256.len() != 64 || !config.sha256.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("\"sha256\" must be the file's 64-digit SHA-256 (or left empty)".into());
    }
    Ok(config)
}

/// The link to fetch for a configured one. A Google Drive share link (`/file/d/ID/view`,
/// `open?id=ID`, `uc?id=ID`) is a web page; the file is at the download address. Any other link
/// is used as written.
pub fn direct_url(url: &str) -> String {
    match drive_id(url) {
        Some(id) => format!(
            "https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t"
        ),
        None => url.to_string(),
    }
}

fn drive_id(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://drive.google.com/")?;
    let id = if let Some(path) = rest.strip_prefix("file/d/") {
        path.split(['/', '?']).next()?
    } else {
        let query = rest.split_once('?')?.1;
        query.split('&').find_map(|pair| pair.strip_prefix("id="))?
    };
    let valid = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    valid.then_some(id)
}

/// Saves `reader` as `dir/file_name` when it is a JAR of at most `max` bytes and, with a `sha256`,
/// has that SHA-256. The bytes go to a `.part` file first, and nothing is kept on any failure.
pub fn save_verified(
    mut reader: impl Read,
    dir: &Path,
    file_name: &str,
    sha256: Option<&str>,
    max: u64,
) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let destination = dir.join(file_name);
    let partial = dir.join(format!("{file_name}.part"));
    let _ = fs::remove_file(&partial);
    let result = (|| -> Result<(), String> {
        let mut file = File::create(&partial)
            .map_err(|e| format!("Could not create the temporary file: {e}"))?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        let mut total: u64 = 0;
        loop {
            let count = reader
                .read(&mut buffer)
                .map_err(|e| format!("Could not read the download: {e}"))?;
            if count == 0 {
                break;
            }
            if total == 0 && !buffer[..count].starts_with(b"PK\x03\x04") {
                return Err(
                    "The link did not give a JAR file (a web page, most likely: check that the file is shared with anyone who has the link)."
                        .into(),
                );
            }
            total += count as u64;
            if total > max {
                return Err(format!(
                    "The download is larger than {} MB.",
                    max / 1_000_000
                ));
            }
            hasher.update(&buffer[..count]);
            file.write_all(&buffer[..count])
                .map_err(|e| format!("Could not write the download: {e}"))?;
        }
        file.flush()
            .map_err(|e| format!("Could not finish writing the download: {e}"))?;
        if total == 0 {
            return Err("The download was empty.".into());
        }
        let actual = format!("{:x}", hasher.finalize());
        if let Some(expected) = sha256.filter(|h| !actual.eq_ignore_ascii_case(h)) {
            return Err(format!(
                "The download's checksum does not match: expected {expected}, got {actual}"
            ));
        }
        if destination.exists() {
            fs::remove_file(&destination)
                .map_err(|e| format!("Could not replace the existing file: {e}"))?;
        }
        fs::rename(&partial, &destination).map_err(|e| format!("Could not save the file: {e}"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result.map(|()| destination)
}

/// Downloads the configured file into the Downloads folder and returns where it is.
pub fn download(config: &Config) -> Result<PathBuf, String> {
    let dir = dirs::download_dir().ok_or("Could not locate the Downloads folder")?;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .build();
    let response = agent
        .get(&direct_url(&config.url))
        .call()
        .map_err(|e| format!("Could not download {}: {e}", config.file_name))?;
    save_verified(
        response.into_reader(),
        &dir,
        &config.file_name,
        Some(config.sha256.as_str()).filter(|h| !h.is_empty()),
        MAX_BYTES,
    )
}

/// Where the configuration is read from.
pub fn config_path() -> PathBuf {
    match std::env::var_os("HELIUM_COMPANION_MOD_CONFIG").filter(|p| !p.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => crate::backend::data_dir().join(CONFIG_FILE),
    }
}

/// The configuration, none when there is no file; an invalid file is an error.
pub fn load(path: &Path) -> Result<Option<Config>, String> {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Could not read {}: {e}", path.display())),
    }
}

/// The configuration read once at the first use (restart the launcher to read it again): the
/// file's, or the built-in one when there is no file.
fn read_once() -> &'static Result<Config, String> {
    static CONFIG: OnceLock<Result<Config, String>> = OnceLock::new();
    CONFIG.get_or_init(|| {
        let result = load(&config_path()).map(|file| file.unwrap_or_else(default_config));
        if let Err(error) = &result {
            eprintln!("Helium Companion Mod button hidden: {error}");
        }
        result
    })
}

/// The configuration the button uses: none only when the file is wrong (see [`problem`]).
pub fn configured() -> Option<&'static Config> {
    read_once().as_ref().ok()
}

/// What is wrong with `companion-mod.json`, when it exists and cannot be used, so the page can say
/// why there is no button.
pub fn problem() -> Option<&'static str> {
    read_once().as_ref().err().map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(extra: &str) -> String {
        format!(
            r#"{{"button":"Download Companion Mod","description":"d","file_name":"helium-companion.jar","url":"https://example.com/a.jar","sha256":"{}"{extra}}}"#,
            "ab".repeat(32)
        )
    }
    const JAR: &[u8] = b"PK\x03\x04 a fake jar";

    fn sha(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    #[test]
    fn a_configuration_needs_a_plain_jar_name_an_https_link_and_a_valid_or_empty_sha256() {
        let ok = parse(&json("")).unwrap();
        assert_eq!(ok.button, "Download Companion Mod");
        assert_eq!(ok.file_name, "helium-companion.jar");
        for (bad, why) in [
            (
                json("").replace("helium-companion.jar", "../x.jar"),
                "file_name",
            ),
            (
                json("").replace("helium-companion.jar", "a/b.jar"),
                "file_name",
            ),
            (
                json("").replace("helium-companion.jar", "mod.exe"),
                "file_name",
            ),
            (json("").replace("https://", "http://"), "url"),
            (json("").replace(&"ab".repeat(32), "abc"), "sha256"),
            (json("").replace("Download Companion Mod", " "), "button"),
            (json(r#","extra":1"#), "not valid"),
        ] {
            let error = parse(&bad).unwrap_err();
            assert!(error.contains(why), "{bad} -> {error}");
        }
        // The description and the hash may be left out (no hash: the download is not checked).
        assert!(parse(&json("").replace(r#""description":"d","#, "")).is_ok());
        let unchecked = parse(&json("").replace(&"ab".repeat(32), "")).unwrap();
        assert_eq!(unchecked.sha256, "");
        // What the button does without a file.
        let built_in = default_config();
        assert_eq!(built_in.file_name, "26.4.jar");
        assert!(built_in.sha256.is_empty());
        assert_eq!(
            direct_url(&built_in.url),
            "https://drive.usercontent.google.com/download?id=18QOtEET8Wwe1z48Hk1M7a6e42USXUwSm&export=download&confirm=t"
        );
    }

    #[test]
    fn drive_share_links_become_download_links_and_others_are_left_alone() {
        let direct =
            "https://drive.usercontent.google.com/download?id=1AbC_d-9&export=download&confirm=t";
        for link in [
            "https://drive.google.com/file/d/1AbC_d-9/view?usp=sharing",
            "https://drive.google.com/file/d/1AbC_d-9",
            "https://drive.google.com/open?id=1AbC_d-9",
            "https://drive.google.com/uc?export=download&id=1AbC_d-9",
        ] {
            assert_eq!(direct_url(link), direct, "{link}");
        }
        for link in [
            "https://example.com/file/d/1AbC/view",
            "https://drive.google.com/drive/folders/1AbC",
            "https://drive.google.com/file/d//view",
        ] {
            assert_eq!(direct_url(link), link);
        }
    }

    #[test]
    fn only_a_jar_with_the_configured_checksum_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        // The right file is saved, replacing an older one, and no .part is left.
        fs::write(dir.join("m.jar"), b"old").unwrap();
        let saved = save_verified(JAR, dir, "m.jar", Some(&sha(JAR)), 1000).unwrap();
        assert_eq!(fs::read(&saved).unwrap(), JAR);
        assert!(!dir.join("m.jar.part").exists());
        // Another file with that name is refused and the saved one stays.
        let other = b"PK\x03\x04 something else";
        let error = save_verified(&other[..], dir, "m.jar", Some(&sha(JAR)), 1000).unwrap_err();
        assert!(error.contains("checksum"), "{error}");
        assert_eq!(fs::read(dir.join("m.jar")).unwrap(), JAR);
        assert!(!dir.join("m.jar.part").exists());
        // A web page (a Drive page for a file that is not shared) is named as one.
        let page = b"<!DOCTYPE html><html>Sign in</html>";
        let error = save_verified(&page[..], dir, "n.jar", Some(&sha(page)), 1000).unwrap_err();
        assert!(error.contains("did not give a JAR"), "{error}");
        assert!(!dir.join("n.jar").exists() && !dir.join("n.jar.part").exists());
        // With no hash the file is kept as it comes, if it is a JAR; a page still is not.
        let unchecked = save_verified(&other[..], dir, "u.jar", None, 1000).unwrap();
        assert_eq!(fs::read(unchecked).unwrap(), other);
        assert!(save_verified(&page[..], dir, "v.jar", None, 1000).is_err());
        assert!(!dir.join("v.jar").exists() && !dir.join("v.jar.part").exists());
        // Too large, and empty.
        let error = save_verified(JAR, dir, "n.jar", Some(&sha(JAR)), 4).unwrap_err();
        assert!(error.contains("larger"), "{error}");
        assert!(save_verified(&b""[..], dir, "n.jar", Some(&sha(b"")), 1000).is_err());
        assert!(!dir.join("n.jar").exists() && !dir.join("n.jar.part").exists());
    }

    #[test]
    fn the_example_file_is_the_built_in_button_and_takes_a_hash() {
        let example = include_str!("../companion-mod.example.json");
        let config = parse(example).unwrap();
        assert_eq!(config, default_config());
        let hash = "0123456789abcdef".repeat(4);
        let filled = example.replace(r#""sha256": """#, &format!(r#""sha256": "{hash}""#));
        assert_eq!(parse(&filled).unwrap().sha256, hash);
    }

    #[test]
    fn no_file_means_no_button_and_a_bad_file_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(CONFIG_FILE);
        assert_eq!(load(&path), Ok(None));
        fs::write(&path, json("")).unwrap();
        assert_eq!(
            load(&path).unwrap().unwrap().file_name,
            "helium-companion.jar"
        );
        fs::write(&path, "{").unwrap();
        assert!(load(&path).is_err());
    }
}
