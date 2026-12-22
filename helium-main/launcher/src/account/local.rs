//! Local profiles have no tokens or Microsoft account privileges.
use super::{helium_skin, Account, Accounts, GameSession};
use crate::i18n::{tr, trf};

pub(super) fn uuid(name: &str) -> String {
    format!("{:032x}", horizon_platform::protocol::offline_uuid(name))
}

pub(super) fn valid(name: &str) -> bool {
    (3..=16).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

impl Accounts {
    /// The active player displayed in the launcher. Authentication always uses selected().
    pub fn playing(&self) -> Option<&Account> {
        self.selected().or_else(|| self.local_player())
    }

    pub fn local_player(&self) -> Option<&Account> {
        let id = self.selected.as_deref()?;
        self.local_profiles().find(|a| a.uuid == id)
    }

    pub fn local_profiles(&self) -> impl Iterator<Item = &Account> {
        self.local_profiles.iter().filter(move |a| {
            valid(&a.name)
                && a.uuid == uuid(&a.name)
                && !self.accounts.iter().any(|s| s.uuid == a.uuid)
        })
    }

    pub fn add_local(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if !valid(name) {
            return Err(tr("Use 3–16 letters (A–Z), numbers or underscores.").into());
        }
        if self
            .local_profiles()
            .any(|a| a.name.eq_ignore_ascii_case(name))
        {
            return Err(
                tr("That offline player already exists. Choose it in the account menu.").into(),
            );
        }
        let id = uuid(name);
        if self.accounts.iter().any(|a| a.uuid == id) {
            return Err(tr("Choose a different player name.").into());
        }
        self.local_profiles.push(Account {
            uuid: id.clone(),
            name: name.into(),
            skin: None,
            cape: None,
        });
        self.selected = Some(id);
        self.offline_player = None;
        Ok(())
    }

    pub fn select_player(&mut self, id: &str) -> Result<(), String> {
        if self.local_profiles().any(|a| a.uuid == id) {
            self.selected = Some(id.into());
            self.offline_player = None;
            Ok(())
        } else {
            self.play_as(id)
        }
    }

    pub fn forget_local(&mut self, id: &str) {
        self.local_profiles.retain(|a| a.uuid != id);
        if self.selected.as_deref() == Some(id) && self.selected().is_none() {
            self.selected = None;
        }
    }
}

pub(super) fn offline_session(player: &Account) -> GameSession {
    let mut session = GameSession {
        file: None,
        offline: Some(trf(
            "{name} selected offline play.",
            &[("name", &player.name)],
        )),
        env: vec![
            ("HORIZON_PLAYER_NAME", player.name.clone()),
            ("HORIZON_ACCOUNT_SESSIONS", String::new()),
            ("HORIZON_SESSION_FILE", String::new()),
        ],
    };
    session.env.extend(helium_skin::launch_look(&player.uuid));
    session
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::{java_player_with, Endpoints, MemoryStore};

    #[test]
    fn helium_local_profiles_are_persistent_and_never_microsoft_sessions() {
        let store = MemoryStore::default();
        let mut accounts = Accounts::default();
        for bad in [
            "",
            "ab",
            "longernamethanallowed",
            "../bad",
            "foo bar",
            "éve",
        ] {
            assert!(accounts.add_local(bad).is_err());
        }
        accounts.add_local(" Alex ").unwrap();
        let alex = accounts.local_player().unwrap().uuid.clone();
        assert_eq!(alex, "36532b5ec4423dbba24cc7e55d0f979a");
        assert!(accounts.add_local("alex").is_err());
        accounts.add_local("MC_02").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("accounts.json");
        accounts.save_to(&file).unwrap();
        let mut saved = Accounts::load_from(&file);
        assert_eq!(saved.playing().unwrap().name, "MC_02");
        assert!(saved.selected().is_none());
        assert!(saved.find("MC_02").is_none());
        assert!(!saved.has_owner(&store));
        assert!(saved.play_as(&alex).is_err());
        saved.select_player(&alex).unwrap();
        let session = offline_session(saved.playing().unwrap());
        assert!(session.file.is_none());
        assert!(session
            .env
            .contains(&("HORIZON_PLAYER_NAME", "Alex".into())));
        assert!(session
            .env
            .contains(&("HORIZON_SESSION_FILE", String::new())));
        assert!(session
            .env
            .contains(&("HORIZON_ACCOUNT_SESSIONS", String::new())));
        let java = java_player_with(&Endpoints::live(), None, &store, &mut saved).unwrap();
        assert_eq!(java.uuid, alex);
        assert_eq!(java.token, "0");
        saved.forget_local(&alex);
        assert!(saved.playing().is_none());
        assert_eq!(saved.local_profiles().count(), 1);
    }
}
