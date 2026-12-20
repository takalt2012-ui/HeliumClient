//! PvP and HUD settings hosted by the same sidebar and controls as Video Settings.
use crate::{
    extras::Item,
    lang,
    options_ui::Event,
    pvp,
    settings::Settings,
    settings_shell::{self as shell, Binding, Group, Output, Row, Screen, Sheet, Value},
    ui_accent::UiAccent,
};

const TITLE: &str = "horizon.pages.pvp";
const GENERAL: &str = "helium.pvp.general";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PvpRow {
    Accent,
    Preset,
    Editor,
    HideOwnIdentity,
    HideOtherIdentities,
    HeliumPresence,
    WorldEdit,
    Option(pvp::Opt),
}

#[derive(Default)]
pub(crate) struct PvpScreen {
    pub(crate) in_world: bool,
}

impl Screen for PvpScreen {
    type Page = &'static str;
    type Row = PvpRow;
    fn title(&self) -> &'static str {
        TITLE
    }
    fn stamp(&self, s: &Settings) -> u64 {
        shell::stamp_of(&(
            &s.extras.pvp,
            s.extras.ui_accent,
            s.extras.hide_own_identity,
            s.extras.hide_other_identities,
            s.extras.helium_presence,
            s.extras.worldedit_cui,
            self.in_world,
        ))
    }
    fn sheets(&self, s: &Settings) -> Vec<Sheet<Self::Page, PvpRow>> {
        let accent = s.extras.ui_accent;
        let mut palette = Row::new(
            PvpRow::Accent,
            lang::get("helium.ui.accent"),
            Value::Slider {
                position: accent.position(),
                steps: Some(6),
                text: lang::get(&format!("helium.ui.color.{}", accent.id())),
            },
        )
        .about(lang::get("helium.ui.accent.tooltip"));
        palette.rainbow = true;
        let general = Group {
            name: GENERAL,
            rows: vec![
                palette,
                Row::new(
                    PvpRow::Preset,
                    lang::get("horizon.pvp.preset"),
                    Value::Press,
                )
                .about(lang::get("horizon.pvp.preset.tooltip")),
                Row::new(
                    PvpRow::Editor,
                    lang::get("horizon.pvp.editor"),
                    Value::Press,
                )
                .about(lang::get("horizon.pvp.editor.tooltip"))
                .live(self.in_world),
                Row::new(
                    PvpRow::HideOwnIdentity,
                    lang::get("helium.nick.own"),
                    Value::Switch(s.extras.hide_own_identity),
                ),
                Row::new(
                    PvpRow::HideOtherIdentities,
                    lang::get("helium.nick.others"),
                    Value::Switch(s.extras.hide_other_identities),
                ),
                Row::new(
                    PvpRow::HeliumPresence,
                    lang::get("helium.presence"),
                    Value::Switch(s.extras.helium_presence),
                )
                .about(lang::get("helium.presence.tooltip")),
                Row::new(
                    PvpRow::WorldEdit,
                    lang::get("helium.worldedit"),
                    Value::Switch(s.extras.worldedit_cui),
                ),
            ],
        };
        let mut sheets = vec![Sheet::new(
            GENERAL,
            lang::get(GENERAL),
            lang::get("horizon.pages.pvp.tooltip"),
            vec![general],
        )];
        let mut groups = Vec::new();
        for entry in pvp::rows() {
            match entry {
                Err(name) => groups.push(Group {
                    name,
                    rows: Vec::new(),
                }),
                Ok(opt) => {
                    let item = Item::Pvp(opt);
                    let value = if let Some(key) = item.key_name() {
                        Value::Binding(Binding::key(key, item.value(&s.extras)))
                    } else if let Some(on) = opt.switch(&s.extras.pvp) {
                        Value::Switch(on)
                    } else {
                        Value::Choice(item.value(&s.extras))
                    };
                    let live = opt
                        .parent()
                        .is_none_or(|parent| parent.switch(&s.extras.pvp) != Some(false));
                    groups.last_mut().unwrap().rows.push(
                        Row::new(PvpRow::Option(opt), item.caption_text(), value)
                            .about(item.description_text())
                            .live(live),
                    );
                }
            }
        }
        for group in groups {
            // Keep all six pages visible at the standard video settings window size.
            // The original section headings remain searchable inside each page.
            let category = match group.name {
                "horizon.pvp.header.crosshair"
                | "horizon.pvp.header.outline"
                | "horizon.pvp.header.hit" => "helium.pvp.aiming",
                "horizon.pvp.header.items" | "horizon.pvp.header.combat" => {
                    "helium.pvp.itemsCombat"
                }
                "horizon.pvp.header.visual" | "horizon.pvp.header.view" => "helium.pvp.visuals",
                other => other,
            };
            if let Some(sheet) = sheets.iter_mut().find(|sheet| sheet.id == category) {
                sheet.groups.push(group);
            } else {
                sheets.push(Sheet::new(
                    category,
                    lang::get(category),
                    lang::get("horizon.pages.pvp.tooltip"),
                    vec![group],
                ));
            }
        }
        sheets
    }
    fn press(&mut self, s: &mut Settings, row: PvpRow, back: bool) -> Vec<Output> {
        match row {
            PvpRow::Accent => return Vec::new(),
            PvpRow::Editor => {
                return if self.in_world {
                    vec![Output::Event(Event::HudEditor)]
                } else {
                    Vec::new()
                };
            }
            PvpRow::Preset => pvp::apply_preset(s),
            PvpRow::HideOwnIdentity => s.extras.hide_own_identity = !s.extras.hide_own_identity,
            PvpRow::HideOtherIdentities => {
                s.extras.hide_other_identities = !s.extras.hide_other_identities
            }
            PvpRow::HeliumPresence => s.extras.helium_presence = !s.extras.helium_presence,
            PvpRow::WorldEdit => s.extras.worldedit_cui = !s.extras.worldedit_cui,
            PvpRow::Option(opt) => opt.cycle(&mut s.extras.pvp, back),
        }
        vec![Output::Event(Event::Changed)]
    }
    fn wheel_step(&mut self, s: &mut Settings, row: PvpRow, back: bool) -> Option<Vec<Output>> {
        match row {
            PvpRow::Option(opt) if Item::Pvp(opt).key_name().is_none() => {
                Some(self.press(s, row, back))
            }
            _ => None,
        }
    }
    fn slide(&mut self, s: &mut Settings, row: PvpRow, position: f32) {
        if row == PvpRow::Accent {
            s.extras.ui_accent = UiAccent::at(position);
            s.extras.ui_accent.activate();
        }
    }
    fn undoes(&self) -> bool {
        true
    }
    fn undo(&mut self, s: &mut Settings, before: &Settings) -> Vec<Output> {
        s.extras.pvp = before.extras.pvp.clone();
        s.extras.hide_own_identity = before.extras.hide_own_identity;
        s.extras.hide_other_identities = before.extras.hide_other_identities;
        s.extras.helium_presence = before.extras.helium_presence;
        s.extras.worldedit_cui = before.extras.worldedit_cui;
        s.extras.ui_accent = before.extras.ui_accent;
        s.extras.ui_accent.activate();
        s.toggle_sprint = before.toggle_sprint;
        s.toggle_crouch = before.toggle_crouch;
        for id in pvp::PRESET_MODS {
            if let (Some(i), Some(old)) = (
                s.mods.installed.iter().position(|m| m.id == id),
                before.mods.installed.iter().position(|m| m.id == id),
            ) && s.mods.is_on(i) != before.mods.is_on(old)
            {
                s.mods.toggle(i);
            }
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extras::Extras;

    #[test]
    fn helium_rainbow_presets_preview_persist_and_undo() {
        let before = Settings::default();
        let mut settings = before.clone();
        let mut page = PvpScreen::default();
        for preset in UiAccent::ALL {
            page.slide(&mut settings, PvpRow::Accent, preset.position());
            assert_eq!(crate::ui_accent::current(), preset);
            assert_eq!(
                Extras::parse(&settings.extras.serialize()).ui_accent,
                preset
            );
        }
        page.slide(&mut settings, PvpRow::Accent, 0.);
        page.undo(&mut settings, &before);
        assert_eq!(crate::ui_accent::current(), UiAccent::Violet);
        assert_eq!(
            Extras::parse("heliumUiAccent:unknown\n").ui_accent,
            UiAccent::Violet
        );
        assert_eq!(Extras::parse("").ui_accent, UiAccent::Violet);
    }
}
