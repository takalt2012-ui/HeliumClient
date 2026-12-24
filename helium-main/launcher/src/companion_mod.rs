//! The Companion Mod download on the owner page, next to "Proceed with download".
//!
//! `companion-mod.json` in the launcher's data folder (`HELIUM_COMPANION_MOD_CONFIG` can point
//! elsewhere) controls the button text, description, output name, URL and optional SHA-256.
//!
//! Supported sources:
//! - A public Google Drive folder: download all files and subfolders into Downloads/<file_name>.
//! - A direct .zip URL: download, verify and extract into a new Downloads/<file_name> folder.
//! - A .jar file URL: download and save one JAR in Downloads/<file_name>.
//!
//! ZIP downloads use a temporary archive file and a temporary extraction directory. The ZIP is
//! removed automatically after extraction, failed extractions are cleaned up, unsafe ZIP paths
//! and symbolic links are rejected, and existing output folders are never overwritten.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// The configuration's file name, in the launcher's data folder.
pub const CONFIG_FILE: &str = "companion-mod.json";
/// Maximum size of a single standalone JAR.
const MAX_JAR_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum size of a downloaded ZIP archive.
const MAX_ZIP_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Limits for the contents of a Drive folder or ZIP archive.
const MAX_FOLDER_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_FOLDER_BYTES: u64 = 20 * 1024 * 1024 * 1024;
const MAX_FOLDER_FILES: usize = 20_000;
const MAX_FOLDER_DEPTH: usize = 16;
/// Seconds to wait before each further try of a request Drive did not answer properly.
const RETRY_WAITS: [u64; 3] = [5, 20, 60];
/// Kept in a Drive folder while a download is unfinished, so the next one can resume it.
const UNFINISHED: &str = ".helium-download-incomplete";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub button: String,
    #[serde(default)]
    pub description: String,
    /// For JARs this is the full filename; for ZIPs and Drive folders it is the output folder.
    pub file_name: String,
    pub url: String,
    /// SHA-256 of a single JAR or ZIP archive; leave empty to skip checksum verification.
    #[serde(default)]
    pub sha256: String,
}

/// What the button does when there is no `companion-mod.json`.
pub fn default_config() -> Config {
    Config {
        button: "Download".into(),
        description: "Downloads and extracts the Helium client files.".into(),
        file_name: "Helium client".into(),
        url: "https://github.com/takalt2012-ui/HeliumClient/releases/download/files-v1/Helium.client.-20261224T042420Z-1-001.zip".into(),
        sha256: "0788b96e310673ff73e99d446912edece47ab1a9be95c898ed9325f3aa4c85d9".into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceKind {
    DriveFolder,
    Zip,
    Jar,
}

fn is_zip_url(url: &str) -> bool {
    url.split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase()
        .ends_with(".zip")
}

fn source_kind(url: &str, file_name: &str) -> SourceKind {
    if folder_id(url).is_some() {
        SourceKind::DriveFolder
    } else if is_zip_url(url) {
        SourceKind::Zip
    } else if file_name.to_ascii_lowercase().ends_with(".jar") {
        SourceKind::Jar
    } else {
        SourceKind::Jar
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
    if !config.url.starts_with("https://") || config.url.contains(char::is_whitespace) {
        return Err("\"url\" must be an https:// link".into());
    }

    let name = &config.file_name;
    let plain_file_name = !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    let plain_folder_name = !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && name.trim_start() == name
        && name.trim_end_matches(['.', ' ']) == name
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '));

    match source_kind(&config.url, name) {
        SourceKind::DriveFolder => {
            if !plain_folder_name {
                return Err("\"file_name\" must be a plain folder name (letters, digits, spaces, . _ -)".into());
            }
            if !config.sha256.is_empty() {
                return Err("\"sha256\" must be empty for a Google Drive folder link".into());
            }
        }
        SourceKind::Zip => {
            if !plain_folder_name {
                return Err("For a ZIP URL, \"file_name\" must be a plain output folder name (letters, digits, spaces, . _ -)".into());
            }
        }
        SourceKind::Jar => {
            if !plain_file_name || !name.to_ascii_lowercase().ends_with(".jar") {
                return Err("For a JAR URL, \"file_name\" must be a plain name ending in .jar (letters, digits, . _ -)".into());
            }
        }
    }

    if !config.sha256.is_empty()
        && (config.sha256.len() != 64 || !config.sha256.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("\"sha256\" must be a 64-digit SHA-256 value (or left empty)".into());
    }
    Ok(config)
}

/// Converts Google Drive file-share links into direct-download links. Other URLs are unchanged.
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

/// Saves a standalone JAR to `dir/file_name`, checking the ZIP/JAR signature and optional hash.
/// A temporary file is used so a failed download never replaces an older file.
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
                return Err("The link did not give a JAR file (it may be a web page; check that the file is shared for anyone with the link).".into());
            }
            total += count as u64;
            if total > max {
                return Err(format!("The JAR is larger than {} MB.", max / 1_000_000));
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
                "The download's SHA-256 does not match: expected {expected}, got {actual}"
            ));
        }
        if destination.exists() {
            fs::remove_file(&destination)
                .map_err(|e| format!("Could not replace the existing JAR: {e}"))?;
        }
        fs::rename(&partial, &destination)
            .map_err(|e| format!("Could not save the JAR: {e}"))
    })();

    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result.map(|()| destination)
}

/// The ID of a Google Drive folder link, if `url` is one.
fn folder_id(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://drive.google.com/drive/")?;
    let (_, path) = rest.split_once("folders/")?;
    let id = path.split(['/', '?', '#']).next()?;
    valid_id(id).then_some(id)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// One file or subfolder of a Google Drive folder.
#[derive(Debug, PartialEq, Eq)]
struct Entry {
    id: String,
    name: String,
    folder: bool,
}

/// Reads the entries of a public folder from Drive's embeddable list page.
fn parse_listing(html: &str) -> Result<Vec<Entry>, String> {
    if !html.contains("flip-entries") {
        return Err("Google Drive did not list the folder (check that it is shared with anyone who has the link).".into());
    }
    let mut entries = Vec::new();
    for chunk in html.split("id=\"entry-").skip(1) {
        let Some((id, rest)) = chunk.split_once('"') else {
            continue;
        };
        let Some(href) = rest
            .split_once("href=\"")
            .and_then(|(_, r)| r.split('"').next())
        else {
            continue;
        };
        let folder = folder_id(href).is_some();
        if !folder && !href.starts_with("https://drive.google.com/file/") {
            continue;
        }
        let name = rest
            .split_once("class=\"flip-entry-title\">")
            .and_then(|(_, r)| r.split_once('<'))
            .map(|(name, _)| unescape(name));
        match name {
            Some(name) if valid_id(id) => entries.push(Entry {
                id: id.to_string(),
                name,
                folder,
            }),
            _ => return Err("Google Drive's folder list could not be read.".into()),
        }
    }
    Ok(entries)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// A Drive name made safe for use as one filesystem component.
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']);
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if cleaned.is_empty() || device {
        format!("_{cleaned}")
    } else {
        cleaned.to_string()
    }
}

/// Drive permits duplicate names. Add a number rather than overwriting an earlier entry.
fn unused_name(name: String, used: &mut HashSet<String>) -> String {
    let mut candidate = name.clone();
    let mut number = 1;
    while !used.insert(candidate.to_lowercase()) {
        number += 1;
        candidate = match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({number}).{ext}"),
            _ => format!("{name} ({number})"),
        };
    }
    candidate
}

/// Saves one Drive file through a `.part` file and returns its size.
fn save_file(mut reader: impl Read, path: &Path, max: u64) -> Result<u64, String> {
    let mut partial_name = path.as_os_str().to_owned();
    partial_name.push(".part");
    let partial = PathBuf::from(partial_name);
    let result = (|| -> std::io::Result<u64> {
        let mut file = File::create(&partial)?;
        let total = std::io::copy(&mut (&mut reader).take(max.saturating_add(1)), &mut file)?;
        file.flush()?;
        Ok(total)
    })()
    .map_err(|e| format!("Could not save {}: {e}", path.display()))
    .and_then(|total| {
        if total > max {
            return Err(format!("{} is over the size limit.", path.display()));
        }
        fs::rename(&partial, path)
            .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        Ok(total)
    });
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// How far the current download has got, for the bar under the button.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// Files saved/extracted, and the number of entries (0 while a Drive folder is being listed).
    pub done: usize,
    pub total: usize,
    /// Bytes read from the current download.
    pub bytes: u64,
    /// Expected download length when the server supplies Content-Length; 0 during extraction.
    pub total_bytes: u64,
    /// Once it has ended: where it was saved, or why it stopped.
    pub finished: Option<Result<String, String>>,
}

impl Progress {
    /// From 0 to 1. ZIP and JAR downloads use real byte progress; folders and extraction use files.
    pub fn fraction(&self) -> f32 {
        if matches!(&self.finished, Some(Ok(_))) {
            return 1.0;
        }
        if self.total_bytes > 0 {
            return (self.bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32;
        }
        if self.total == 0 {
            return 0.0;
        }
        (self.done as f32 / self.total as f32).clamp(0.0, 1.0)
    }
}

static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);
static CHANGED: AtomicBool = AtomicBool::new(false);

fn update(change: impl FnOnce(&mut Progress)) {
    let mut progress = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
    change(progress.get_or_insert_with(Progress::default));
    CHANGED.store(true, Ordering::SeqCst);
}

/// The download under way or last ended, none before the first.
pub fn progress() -> Option<Progress> {
    PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Whether the progress moved since this was last asked, so the window can draw again.
pub fn progress_changed() -> bool {
    CHANGED.swap(false, Ordering::SeqCst)
}

/// Counts the bytes read through it into the progress.
struct Counted<R>(R);

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.0.read(buffer)?;
        if count > 0 {
            update(|p| p.bytes = p.bytes.saturating_add(count as u64));
        }
        Ok(count)
    }
}

/// One file of a Drive folder and where it should be saved.
struct Wanted {
    id: String,
    path: PathBuf,
}

/// Lists the Drive folder and its subfolders before downloading so the bar knows the file count.
fn list_folder(
    agent: &ureq::Agent,
    id: &str,
    dir: &Path,
    depth: usize,
    folders: &mut Vec<PathBuf>,
    files: &mut Vec<Wanted>,
) -> Result<(), String> {
    if depth > MAX_FOLDER_DEPTH {
        return Err("The folder is nested too deeply.".into());
    }
    let entries = retry(&RETRY_WAITS, || {
        let html = agent
            .get(&format!("https://drive.google.com/embeddedfolderview?id={id}"))
            .call()
            .map_err(|e| format!("Could not list the Drive folder: {e}"))?
            .into_string()
            .map_err(|e| format!("Could not read the Drive folder list: {e}"))?;
        parse_listing(&html)
    })?;
    if depth == 0 && entries.is_empty() {
        return Err("The Drive folder has no files to download.".into());
    }
    folders.push(dir.to_path_buf());
    let mut used = HashSet::new();
    for entry in entries {
        let name = unused_name(safe_name(&entry.name), &mut used);
        let path = dir.join(&name);
        if entry.folder {
            list_folder(agent, &entry.id, &path, depth + 1, folders, files)?;
            continue;
        }
        if files.len() >= MAX_FOLDER_FILES {
            return Err("The folder has too many files.".into());
        }
        files.push(Wanted { id: entry.id, path });
        update(|_| {});
    }
    Ok(())
}

/// Runs `attempt`, and tries again after each listed wait when the request fails.
fn retry<T>(waits: &[u64], mut attempt: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    for wait in waits {
        if let Ok(value) = attempt() {
            return Ok(value);
        }
        std::thread::sleep(Duration::from_secs(*wait));
    }
    attempt()
}

/// Downloads one file from a Drive folder to `path` and returns its size.
fn download_file(agent: &ureq::Agent, id: &str, path: &Path, max: u64) -> Result<u64, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let url = format!("https://drive.google.com/uc?id={id}");
    let response = agent
        .get(&direct_url(&url))
        .call()
        .map_err(|e| format!("Could not download {name}: {e}"))?;
    let lower = name.to_ascii_lowercase();
    if response.content_type() == "text/html"
        && !(lower.ends_with(".html") || lower.ends_with(".htm"))
    {
        return Err(format!("Google Drive did not give {name} (it may not be shared, or its download limit was reached)."));
    }
    save_file(Counted(response.into_reader()), path, max)
}

/// Downloads a Drive folder and its subfolders. A later attempt resumes complete files.
fn download_folder(agent: &ureq::Agent, id: &str, dir: &Path) -> Result<(), String> {
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    list_folder(agent, id, dir, 0, &mut folders, &mut files)?;
    for folder in &folders {
        fs::create_dir_all(folder)
            .map_err(|e| format!("Could not create {}: {e}", folder.display()))?;
    }
    let unfinished = dir.join(UNFINISHED);
    let resuming = unfinished.exists();
    fs::write(&unfinished, b"")
        .map_err(|e| format!("Could not write in {}: {e}", dir.display()))?;
    update(|p| {
        p.total = files.len();
        p.done = 0;
        p.total_bytes = 0;
    });

    let mut left = MAX_FOLDER_BYTES;
    for Wanted { id, path } in &files {
        if !(resuming && path.is_file()) {
            let max = left.min(MAX_FOLDER_FILE_BYTES);
            let size = retry(&RETRY_WAITS, || download_file(agent, id, path, max))
                .map_err(|e| format!("{e} Press Download again to carry on from here."))?;
            left = left.saturating_sub(size);
        }
        update(|p| p.done += 1);
    }
    let _ = fs::remove_file(&unfinished);
    Ok(())
}

/// Rejects ZIP paths that are unsafe or not portable to Windows     if !folder && !href.starts_with("https://drive.google.com/file/") {
            continue;
        }
        let name = rest
            .split_once("class=\"flip-entry-title\">")
            .and_then(|(_, r)| r.split_once('<'))
            .map(|(name, _)| unescape(name));
        match name {
            Some(name) if valid_id(id) => entries.push(Entry {
                id: id.to_string(),
                name,
                folder,
            }),
            _ => return Err("Google Drive's folder list could not be read.".into()),
        }
    }
    Ok(entries)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// A Drive name as a name that stays inside its folder and that every system accepts.
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // Windows drops trailing dots and spaces, which also covers "." and "..".
    let cleaned = cleaned.trim_end_matches(['.', ' ']);
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if cleaned.is_empty() || device {
        format!("_{cleaned}")
    } else {
        cleaned.to_string()
    }
}

/// Drive allows two entries with one name; the later ones get a number, so none is overwritten.
fn unused_name(name: String, used: &mut HashSet<String>) -> String {
    let mut candidate = name.clone();
    let mut number = 1;
    while !used.insert(candidate.to_lowercase()) {
        number += 1;
        candidate = match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({number}).{ext}"),
            _ => format!("{name} ({number})"),
        };
    }
    candidate
}

/// Saves `reader` as `path` through a `.part` file, and returns its size; nothing is kept on failure.
fn save_file(mut reader: impl Read, path: &Path, max: u64) -> Result<u64, String> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".part");
    let partial = PathBuf::from(partial);
    let result = (|| -> std::io::Result<u64> {
        let mut file = File::create(&partial)?;
        let total = std::io::copy(&mut (&mut reader).take(max.saturating_add(1)), &mut file)?;
        file.flush()?;
        Ok(total)
    })()
    .map_err(|e| format!("Could not save {}: {e}", path.display()))
    .and_then(|total| {
        if total > max {
            return Err(format!("{} is over the size limit.", path.display()));
        }
        fs::rename(&partial, path)
            .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
        Ok(total)
    });
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// Whether `path` is an installed game's JAR, `versions/<version>/<version>.jar`: Mojang's file,
/// which may not be passed on.
fn is_game_jar(path: &Path) -> bool {
    let mut parts = path
        .iter()
        .rev()
        .map(|part| part.to_string_lossy().to_ascii_lowercase());
    match (parts.next(), parts.next(), parts.next()) {
        (Some(file), Some(version), Some(versions)) => {
            versions == "versions" && file == format!("{version}.jar")
        }
        _ => false,
    }
}

/// How far the download has got, for the bar under the button.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// Files saved, and how many there are (0 while the folder is still being listed).
    pub done: usize,
    pub total: usize,
    /// Bytes saved so far.
    pub bytes: u64,
    /// Once it has ended: where it was saved, or why it stopped.
    pub finished: Option<Result<String, String>>,
}

impl Progress {
    /// From 0 to 1, by files: Drive's list gives no sizes.
    pub fn fraction(&self) -> f32 {
        match (&self.finished, self.total) {
            (Some(Ok(_)), _) => 1.0,
            (_, 0) => 0.0,
            _ => (self.done as f32 / self.total as f32).min(1.0),
        }
    }
}

static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);
static CHANGED: AtomicBool = AtomicBool::new(false);

fn update(change: impl FnOnce(&mut Progress)) {
    let mut progress = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
    change(progress.get_or_insert_with(Progress::default));
    CHANGED.store(true, Ordering::SeqCst);
}

/// The download under way or last ended, none before the first.
pub fn progress() -> Option<Progress> {
    PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Whether the progress moved since this was last asked, so the window draws again.
pub fn progress_changed() -> bool {
    CHANGED.swap(false, Ordering::SeqCst)
}

/// Counts the bytes read through it into the progress.
struct Counted<R>(R);

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.0.read(buffer)?;
        update(|p| p.bytes += count as u64);
        Ok(count)
    }
}

/// One file of a Drive folder, and where it goes.
struct Wanted {
    id: String,
    path: PathBuf,
}

/// Lists the Drive folder `id` and its subfolders, as they will be laid out in `dir`. The whole
/// list is read before anything is downloaded, so the progress bar knows where the end is.
fn list_folder(
    agent: &ureq::Agent,
    id: &str,
    dir: &Path,
    depth: usize,
    folders: &mut Vec<PathBuf>,
    files: &mut Vec<Wanted>,
) -> Result<(), String> {
    if depth > MAX_FOLDER_DEPTH {
        return Err("The folder is nested too deeply.".into());
    }
    let entries = retry(&RETRY_WAITS, || {
        let html = agent
            .get(&format!(
                "https://drive.google.com/embeddedfolderview?id={id}"
            ))
            .call()
            .map_err(|e| format!("Could not list the Drive folder: {e}"))?
            .into_string()
            .map_err(|e| format!("Could not read the Drive folder list: {e}"))?;
        parse_listing(&html)
    })?;
    if depth == 0 && entries.is_empty() {
        return Err("The Drive folder has no files to download.".into());
    }
    folders.push(dir.to_path_buf());
    let mut used = HashSet::new();
    for entry in entries {
        let name = unused_name(safe_name(&entry.name), &mut used);
        let path = dir.join(&name);
        if entry.folder {
            list_folder(agent, &entry.id, &path, depth + 1, folders, files)?;
            continue;
        }
        if is_game_jar(&path) {
            return Err(
                "This folder is an installed Minecraft, which can't be shared. Link the mod's folder instead."
                    .into(),
            );
        }
        if files.len() >= MAX_FOLDER_FILES {
            return Err("The folder has too many files.".into());
        }
        files.push(Wanted { id: entry.id, path });
        // Says the listing is still going.
        update(|_| {});
    }
    Ok(())
}

/// Runs `attempt`, and again after each of `waits` seconds while it fails.
fn retry<T>(waits: &[u64], mut attempt: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    for wait in waits {
        if let Ok(value) = attempt() {
            return Ok(value);
        }
        std::thread::sleep(Duration::from_secs(*wait));
    }
    attempt()
}

/// Downloads one file of a Drive folder to `path` and returns its size.
fn download_file(agent: &ureq::Agent, id: &str, path: &Path, max: u64) -> Result<u64, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let url = format!("https://drive.google.com/uc?id={id}");
    let response = agent
        .get(&direct_url(&url))
        .call()
        .map_err(|e| format!("Could not download {name}: {e}"))?;
    // Drive answers with a web page instead of the file when it is not shared or over quota.
    let lower = name.to_ascii_lowercase();
    if response.content_type() == "text/html"
        && !(lower.ends_with(".html") || lower.ends_with(".htm"))
    {
        return Err(format!(
            "Google Drive did not give {name} (it may not be shared, or its download limit was reached)."
        ));
    }
    save_file(Counted(response.into_reader()), path, max)
}

/// Downloads the Drive folder `id` and its subfolders into `dir`. A file that still fails after
/// a few tries stops it, and downloading again carries on with the files that are missing. After
/// a finished download, another one replaces the files and leaves any others alone.
fn download_folder(agent: &ureq::Agent, id: &str, dir: &Path) -> Result<(), String> {
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    list_folder(agent, id, dir, 0, &mut folders, &mut files)?;
    for folder in &folders {
        fs::create_dir_all(folder)
            .map_err(|e| format!("Could not create {}: {e}", folder.display()))?;
    }
    let unfinished = dir.join(UNFINISHED);
    let resuming = unfinished.exists();
    fs::write(&unfinished, b"")
        .map_err(|e| format!("Could not write in {}: {e}", dir.display()))?;
    update(|p| p.total = files.len());
    let mut left = MAX_FOLDER_BYTES;
    for Wanted { id, path } in &files {
        // A file is only given its name once it is whole (`save_file`).
        if !(resuming && path.is_file()) {
            let max = left.min(MAX_FOLDER_FILE_BYTES);
            let size = retry(&RETRY_WAITS, || download_file(agent, id, path, max))
                .map_err(|e| format!("{e} Press Download again to carry on from here."))?;
            left -= size;
        }
        update(|p| p.done += 1);
    }
    // Left behind, it only makes the next download skip the files already here.
    let _ = fs::remove_file(&unfinished);
    Ok(())
}

/// Downloads the configured file or folder into the Downloads folder and returns where it is.
pub fn download(config: &Config) -> Result<PathBuf, String> {
    // A folder takes a while, and two downloads at once would write the same files.
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("The download is already running.".into());
    }
    update(|p| *p = Progress::default());
    let result = download_now(config);
    update(|p| {
        p.finished = Some(match &result {
            Ok(path) => Ok(path.display().to_string()),
            Err(error) => Err(error.clone()),
        })
    });
    BUSY.store(false, Ordering::SeqCst);
    result
}

fn download_now(config: &Config) -> Result<PathBuf, String> {
    let dir = dirs::download_dir().ok_or("Could not locate the Downloads folder")?;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .build();
    if let Some(id) = folder_id(&config.url) {
        let destination = dir.join(&config.file_name);
        download_folder(&agent, id, &destination)?;
        return Ok(destination);
    }
    let response = agent
        .get(&direct_url(&config.url))
        .call()
        .map_err(|e| format!("Could not download {}: {e}", config.file_name))?;
    update(|p| p.total = 1);
    save_verified(
        Counted(response.into_reader()),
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
            r#"{{"button":"Download JAR","description":"d","file_name":"helium-companion.jar","url":"https://example.com/a.jar","sha256":"{}"{extra}}}"#,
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
        assert_eq!(ok.button, "Download JAR");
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
            (json("").replace("Download JAR", " "), "button"),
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
        assert_eq!(built_in.file_name, "Helium client");
        assert!(built_in.sha256.is_empty());
        assert_eq!(
            folder_id(&built_in.url),
            Some("1Lw96EpZ-UWf5uLPC1DPUZOt51lWBa0hN")
        );
    }

    #[test]
    fn an_installed_games_jar_is_recognised() {
        assert!(is_game_jar(Path::new("x/versions/26.4/26.4.jar")));
        assert!(!is_game_jar(Path::new("x/mods/helium.jar")));
    }

    #[test]
    fn a_folder_list_gives_its_files_and_subfolders_with_safe_names() {
        let entry = |id: &str, href: &str, name: &str| {
            format!(
                r#"<div class="flip-entry" id="entry-{id}"><a href="{href}"><div class="flip-entry-title">{name}</div></a></div>"#
            )
        };
        let html = format!(
            r#"<div class="flip-entries">{}{}{}</div>"#,
            entry(
                "a1",
                "https://drive.google.com/file/d/a1/view?usp=drive_web",
                "A &amp; B.jar"
            ),
            entry("b2", "https://drive.google.com/drive/folders/b2", "mods"),
            entry("c3", "https://docs.google.com/document/d/c3/edit", "notes"),
        );
        let entries = parse_listing(&html).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            (entries[0].name.as_str(), entries[0].folder),
            ("A & B.jar", false)
        );
        assert_eq!((entries[1].id.as_str(), entries[1].folder), ("b2", true));
        assert!(parse_listing("<html>Sign in</html>").is_err());
        for (name, safe) in [
            ("..", "_"),
            ("a/b", "a_b"),
            ("x. ", "x"),
            ("con.txt", "_con.txt"),
        ] {
            assert_eq!(safe_name(name), safe);
        }
        let mut used = HashSet::new();
        assert_eq!(unused_name("a.jar".into(), &mut used), "a.jar");
        assert_eq!(unused_name("A.jar".into(), &mut used), "A (2).jar");
    }

    #[test]
    fn a_failed_request_is_tried_again() {
        let mut tries = 0;
        let answer = retry(&[0, 0], || {
            tries += 1;
            if tries < 3 {
                Err("no".into())
            } else {
                Ok(tries)
            }
        });
        assert_eq!(answer, Ok(3));
        assert_eq!(retry(&[0], || Err::<(), _>("no".into())), Err("no".into()));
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
    fn the_example_file_is_the_built_in_button_and_only_a_file_link_takes_a_hash() {
        let example = include_str!("../companion-mod.example.json");
        let config = parse(example).unwrap();
        assert_eq!(config, default_config());
        let hash = "0123456789abcdef".repeat(4);
        let filled = example.replace(r#""sha256": """#, &format!(r#""sha256": "{hash}""#));
        // The built-in link is a folder, which has no single hash.
        assert!(parse(&filled).unwrap_err().contains("folder"));
        let file = filled
            .replace(&config.url, "https://example.com/a.jar")
            .replace(&config.file_name, "a.jar");
        assert_eq!(parse(&file).unwrap().sha256, hash);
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
