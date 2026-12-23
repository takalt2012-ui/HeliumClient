use mod_api::{
    ClientHost, ConfigFileError, ConfigPath, WorldDepth, WorldDrawContext, WorldLine, WorldText,
};
use std::collections::BTreeMap;

const LIMIT: usize = 32;

/// The waypoint file, and the one an earlier version wrote for an address typed with the
/// default port.
fn paths(host: &dyn ClientHost) -> Option<(ConfigPath, Option<ConfigPath>)> {
    fn encode(value: &str) -> String {
        // Bound each filesystem component, including for long DNS and save names.
        value
            .as_bytes()
            .chunks(48)
            .map(|chunk| chunk.iter().map(|b| format!("{b:02x}")).collect::<String>())
            .collect::<Vec<_>>()
            .join("/")
    }
    let server = host.client_session().client_server()?;
    let mut legacy = None;
    let (group, key) = if let Some(save) = server.save_folder {
        ("saves", save)
    } else {
        let addr = server.address?;
        // Secret or redacted invites do not identify a persistent server.
        if addr.is_empty() || addr.starts_with("friend:") || addr.contains(['<', '>', '…']) {
            return None;
        }
        let typed = addr.to_ascii_lowercase();
        let plain = typed.strip_suffix(":25565").unwrap_or(&typed).to_owned();
        if plain != typed {
            legacy = Some(typed);
        }
        ("servers", plain)
    };
    let file = |key: &str| {
        ConfigPath::new(&format!(
            "markers/{}/{}/dimension/{}.json",
            group,
            encode(key),
            encode(host.dimension())
        ))
        .ok()
    };
    Some((file(&key)?, legacy.and_then(|key| file(&key))))
}

#[derive(Default)]
pub struct Markers {
    path: Option<ConfigPath>,
    manual: BTreeMap<String, [i32; 3]>,
    death: Option<[i32; 3]>,
    readable: bool,
}

impl Markers {
    fn sync(&mut self, host: &dyn ClientHost) {
        let (path, legacy) = paths(host).map_or((None, None), |(p, l)| (Some(p), l));
        if self.path == path {
            return;
        }
        self.manual.clear();
        self.readable = true;
        if let Some(p) = &path {
            let mut read = host.data_files().read(p);
            if matches!(read, Err(ConfigFileError::NotFound))
                && let Some(old) = &legacy
            {
                read = host.data_files().read(old);
            }
            match read {
                Ok(bytes) => match serde_json::from_slice::<BTreeMap<String, [i32; 3]>>(&bytes) {
                    Ok(points) if points.len() <= LIMIT && points.keys().all(|s| valid_name(s)) => {
                        self.manual = points
                    }
                    _ => self.readable = false,
                },
                Err(ConfigFileError::NotFound) => (),
                Err(_) => self.readable = false,
            }
        }
        self.path = path;
    }

    pub fn update(&mut self, host: &dyn ClientHost, death: bool) {
        self.sync(host);
        self.death = if death {
            host.local_player()
                .and_then(|p| p.last_death_location(host))
                .filter(|d| d.dimension().to_string() == host.dimension())
                .map(|d| {
                    let p = d.pos();
                    [p.x, p.y, p.z]
                })
        } else {
            None
        };
    }

    pub fn edit(&mut self, host: &dyn ClientHost, action: &str, name: &str) -> &'static str {
        self.sync(host);
        let Some(path) = &self.path else {
            return "helium_companion.marker_error";
        };
        if !self.readable {
            return "helium_companion.file_error";
        }
        if !valid_name(name) {
            return "helium_companion.marker_name";
        }
        let mut updated = self.manual.clone();
        let reply = match action {
            "set" => {
                if !updated.contains_key(name) && updated.len() >= LIMIT {
                    return "helium_companion.marker_limit";
                }
                let Some(pos) = host
                    .local_player()
                    .and_then(|p| p.entity().block_position(host))
                else {
                    return "helium_companion.marker_error";
                };
                updated.insert(name.to_owned(), pos);
                "helium_companion.marker_saved"
            }
            "clear" => {
                if updated.remove(name).is_none() {
                    return "helium_companion.marker_missing";
                }
                "helium_companion.marker_cleared"
            }
            _ => return "helium_companion.marker_usage",
        };
        let Ok(bytes) = serde_json::to_vec(&updated) else {
            return "helium_companion.file_error";
        };
        if host.data_files().write(path, &bytes).is_err() {
            return "helium_companion.file_error";
        }
        self.manual = updated;
        reply
    }

    pub fn summary(&mut self, host: &dyn ClientHost) -> String {
        self.sync(host);
        self.manual
            .iter()
            .map(|(name, p)| format!("{name} ({}, {}, {})", p[0], p[1], p[2]))
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub fn draw(&self, draw: &mut dyn WorldDrawContext) {
        let points = self
            .manual
            .iter()
            .map(|(name, pos)| (Some(name), pos, 0xffbda7ff))
            .chain(self.death.iter().map(|pos| (None, pos, 0xffec5669)));
        for (label, pos, color) in points {
            let [x, y, z] = pos.map(f64::from);
            let top = [x + 0.5, y + 8., z + 0.5];
            let _ = draw.lines(&[WorldLine::new(
                [x + 0.5, y, z + 0.5],
                top,
                color,
                2.,
                WorldDepth::Tested,
            )]);
            if let Some(name) = label {
                let _ = draw.text(
                    &WorldText::new(top, name.as_str(), color, WorldDepth::Tested)
                        .scale_with_distance(),
                );
            }
        }
    }
}

fn valid_name(name: &str) -> bool {
    (1..=24).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
