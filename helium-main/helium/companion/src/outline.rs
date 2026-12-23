//! Per-species overrides for the crosshair target outline.
use mod_api::{ClientHost, ConfigFileError, ConfigPath};
use std::collections::BTreeMap;

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Color {
    Off,
    Violet,
    Amber,
    White,
    Red,
    Green,
    Blue,
}
impl Color {
    fn rgb(self) -> Option<u32> {
        Some(match self {
            Self::Off => return None,
            Self::Violet => 0xa98aff,
            Self::Amber => 0xffb347,
            Self::White => 0xffffff,
            Self::Red => 0xff6666,
            Self::Green => 0x66dd88,
            Self::Blue => 0x66aaff,
        })
    }
}

#[derive(Default)]
pub struct Species {
    loaded: bool,
    readable: bool,
    rules: BTreeMap<String, Color>,
}
impl Species {
    fn path() -> ConfigPath {
        ConfigPath::new("species-outlines.json").expect("fixed name")
    }
    pub fn load(&mut self, host: &dyn ClientHost) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.readable = match host.data_files().read(&Self::path()) {
            Err(ConfigFileError::NotFound) => true,
            Ok(data) if data.len() <= 65536 => {
                match serde_json::from_slice::<BTreeMap<String, Color>>(&data) {
                    Ok(rules) if rules.len() <= 256 => {
                        self.rules = rules;
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }
    pub fn color(&self, kind: &str, default: u32) -> Option<u32> {
        self.rules.get(kind).map_or(Some(default), |c| c.rgb())
    }
    pub fn edit(
        &mut self,
        host: &dyn ClientHost,
        kind: &str,
        color: &str,
    ) -> Result<(), &'static str> {
        self.load(host);
        if !self.readable {
            return Err("helium_companion.settings_error");
        }
        let kind = if kind.contains(':') {
            kind.to_owned()
        } else {
            format!("minecraft:{kind}")
        };
        if kind.len() > 128
            || !kind
                .split_once(':')
                .is_some_and(|(ns, path)| !ns.is_empty() && !path.is_empty() && !path.contains(':'))
            || !kind
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b":_/.-".contains(&b))
        {
            return Err("helium_companion.outline_usage");
        }
        let mut rules = self.rules.clone();
        if color == "default" {
            rules.remove(&kind);
        } else {
            let c = match color {
                "off" => Color::Off,
                "violet" => Color::Violet,
                "amber" => Color::Amber,
                "white" => Color::White,
                "red" => Color::Red,
                "green" => Color::Green,
                "blue" => Color::Blue,
                _ => return Err("helium_companion.outline_usage"),
            };
            rules.insert(kind, c);
        }
        if rules.len() > 256 {
            return Err("helium_companion.outline_limit");
        }
        let data = serde_json::to_vec(&rules).map_err(|_| "helium_companion.settings_error")?;
        host.data_files()
            .write(&Self::path(), &data)
            .map_err(|_| "helium_companion.settings_error")?;
        self.rules = rules;
        Ok(())
    }
}
