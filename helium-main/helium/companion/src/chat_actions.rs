//! Local actions triggered by phrases in received chat.
use mod_api::{ClientHost, ConfigFileError, ConfigPath};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Bell,
    Start,
    Pause,
}

#[derive(Clone, Deserialize, Serialize)]
struct Rule {
    action: Action,
    phrase: String,
}

const USAGE: &str = "helium_companion.trigger_usage";
const FILE_ERROR: &str = "helium_companion.settings_error";
type Rules = [Option<Rule>; 3];

#[derive(Default)]
pub struct ChatActions {
    rules: Option<Rules>,
    last: [Option<u64>; 3],
}

fn valid_phrase(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 180 && !s.chars().any(char::is_control)
}

impl ChatActions {
    fn path() -> ConfigPath {
        ConfigPath::new("chat-actions.json").expect("fixed file name")
    }

    fn load(&mut self, host: &dyn ClientHost) -> Result<(), &'static str> {
        if self.rules.is_none() {
            let values: Rules = match host.data_files().read(&Self::path()) {
                Ok(data) if data.len() <= 4096 => {
                    serde_json::from_slice(&data).map_err(|_| FILE_ERROR)?
                }
                Err(ConfigFileError::NotFound) => Default::default(),
                _ => return Err(FILE_ERROR),
            };
            if values
                .iter()
                .flatten()
                .any(|rule| !valid_phrase(&rule.phrase))
            {
                return Err(FILE_ERROR);
            }
            self.rules = Some(values);
        }
        Ok(())
    }

    pub fn edit(&mut self, host: &dyn ClientHost, args: &str) -> Result<(), &'static str> {
        let (slot, rest) = args.trim().split_once(' ').ok_or(USAGE)?;
        let slot = slot
            .parse::<usize>()
            .ok()
            .filter(|v| (1..=3).contains(v))
            .ok_or(USAGE)?
            - 1;
        let rest = rest.trim();
        let value = if rest == "off" {
            None
        } else {
            let (action, phrase) = rest.split_once(' ').ok_or(USAGE)?;
            let phrase = phrase.trim().to_lowercase();
            if !valid_phrase(&phrase) {
                return Err(USAGE);
            }
            let action = match action {
                "bell" => Action::Bell,
                "start" => Action::Start,
                "pause" => Action::Pause,
                _ => return Err(USAGE),
            };
            Some(Rule { action, phrase })
        };
        self.load(host)?;
        let mut next = self.rules.clone().ok_or(FILE_ERROR)?;
        next[slot] = value;
        let data = serde_json::to_vec(&next).map_err(|_| FILE_ERROR)?;
        host.data_files()
            .write(&Self::path(), &data)
            .map_err(|_| FILE_ERROR)?;
        self.rules = Some(next);
        self.last[slot] = None;
        Ok(())
    }

    pub fn received(&mut self, host: &dyn ClientHost, message: &str, now: u64) -> Vec<Action> {
        if self.load(host).is_err() {
            return Vec::new();
        }
        self.matching(message, now)
    }

    fn matching(&mut self, message: &str, now: u64) -> Vec<Action> {
        let Some(rules) = &self.rules else {
            return Vec::new();
        };
        let message = message.to_lowercase();
        let mut actions = Vec::new();
        for (slot, rule) in rules.iter().enumerate() {
            let Some(rule) = rule else { continue };
            if message.contains(&rule.phrase)
                && self.last[slot].is_none_or(|at| now.saturating_sub(at) >= 2000)
            {
                self.last[slot] = Some(now);
                if !actions.contains(&rule.action) {
                    actions.push(rule.action);
                }
            }
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_phrases_trigger_independently_and_ignore_immediate_repeats() {
        let mut actions = ChatActions {
            rules: Some([
                Some(Rule {
                    action: Action::Start,
                    phrase: "race begins".into(),
                }),
                Some(Rule {
                    action: Action::Bell,
                    phrase: "finish".into(),
                }),
                None,
            ]),
            ..Default::default()
        };
        assert_eq!(actions.matching("Race Begins!", 10), [Action::Start]);
        assert!(actions.matching("Race Begins!", 500).is_empty());
        assert_eq!(actions.matching("Finish", 505), [Action::Bell]);
        assert_eq!(actions.matching("Race Begins!", 2050), [Action::Start]);
    }
}
