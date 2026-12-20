//! The native Wardrobe page (the module keeps its old spelling). Both this page and the optional --skins tool use helium-skins.
use super::*;
use account::wardrove::{self as library, Change, Model};
use gpui::{ExternalPaths, RenderImage};
use std::sync::Arc;

struct Item {
    id: String,
    name: String,
    model: Model,
    preview: Arc<RenderImage>,
    worn: bool,
}

#[derive(Default)]
pub(super) struct Wardrove {
    pub(super) busy: bool,
    loaded_for: Option<String>,
    items: Vec<Item>,
    message: Option<String>,
    error: Option<String>,
    capes: Option<serde_json::Value>,
    /// The Helium player badge switch; none until it has been read.
    presence: Option<bool>,
}

impl Wardrove {
    pub(super) fn refresh(&mut self) {
        self.loaded_for = None;
    }
}

fn preview(item: &library::Texture, scale: f32) -> Arc<RenderImage> {
    let pixels = if item.model == Model::Cape {
        let mut panel = image::RgbaImage::new(16, 32);
        let patch = image::imageops::crop_imm(&item.pixels, 1, 1, 10, 16).to_image();
        image::imageops::overlay(&mut panel, &patch, 3, 8);
        panel.pixels().map(|p| p.0).collect()
    } else {
        player_doll::front(&item.pixels, item.model == Model::Slim)
    };
    art::bake(&pixels, 16, 32, 3., scale)
}

fn load(player: &str, scale: f32) -> Result<(Vec<Item>, usize), String> {
    let library = library::load()?;
    let worn = ["skin", "cape"].map(|slot| {
        let (path, _) = account::helium_skin::look_path(player, slot)?;
        Some(path.file_stem()?.to_str()?.to_owned())
    });
    let items = library
        .items
        .into_iter()
        .map(|item| Item {
            preview: preview(&item, scale),
            worn: worn.iter().flatten().any(|id| id == &item.id),
            id: item.id,
            name: item.name,
            model: item.model,
        })
        .collect();
    Ok((items, library.skipped))
}

impl Launcher {
    fn wardrove_player(&self) -> &str {
        self.accounts.playing().map_or("local", |a| a.uuid.as_str())
    }

    fn wardrove_action(&mut self, change: Option<Change>, cx: &mut Context<Self>) {
        if self.wardrove.busy {
            return;
        }
        let player = self.wardrove_player().to_owned();
        let scale = self.scale;
        let message = match &change {
            Some(Change::Import(..)) => {
                Some("Added to your library. Select Wear in Helium to use it.")
            }
            Some(Change::Remove(_)) => Some("Removed from your library."),
            Some(Change::Reset(_)) | Some(Change::Wear(_)) => {
                Some("Saved. Restart the game to see the change.")
            }
            Some(Change::SetOfficialSkin(_)) | Some(Change::Capes(Some(_))) => {
                Some("Minecraft profile updated. Helium overrides take priority.")
            }
            _ => None,
        };
        self.wardrove.busy = true;
        self.wardrove.error = None;
        self.wardrove.message = None;
        self.wardrove.loaded_for = Some(player.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let id = player.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let capes = match change {
                        Some(change) => library::change(&id, change)?,
                        None => None,
                    };
                    let (items, skipped) = load(&id, scale)?;
                    let presence = horizon_launcher::helium_features::enabled(
                        horizon_launcher::helium_features::PRESENCE,
                    );
                    Ok::<_, String>((capes, items, skipped, presence.ok()))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.wardrove.busy = false;
                if this.wardrove_player() != player {
                    this.wardrove.refresh();
                } else {
                    match result {
                        Ok((capes, items, skipped, presence)) => {
                            this.wardrove.items = items;
                            this.wardrove.presence = presence;
                            if capes.is_some() {
                                this.wardrove.capes = capes;
                            }
                            this.wardrove.message = message.map(|s| tr(s).to_owned());
                            if skipped > 0 {
                                let warning = tr("Some saved textures could not be read.");
                                this.wardrove.error = Some(warning.into());
                            }
                            this.doll = Default::default();
                        }
                        Err(e) => this.wardrove.error = Some(e),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn wardrove_presence(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.wardrove.busy {
            return;
        }
        self.wardrove.busy = true;
        self.wardrove.error = None;
        self.wardrove.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    horizon_launcher::helium_features::set(
                        horizon_launcher::helium_features::PRESENCE,
                        if on { "true" } else { "false" },
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.wardrove.busy = false;
                match result {
                    Ok(()) => {
                        this.wardrove.presence = Some(on);
                        this.wardrove.message =
                            Some(tr("Saved. Restart the game to see the change.").to_owned());
                    }
                    Err(e) => this.wardrove.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_texture(&mut self, model: Model, cx: &mut Context<Self>) {
        if self.wardrove.busy {
            return;
        }
        let player = self.wardrove_player().to_owned();
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Import").into()),
        });
        cx.spawn(async move |this, cx| {
            let result = paths.await;
            let _ =
                this.update(cx, |this, cx| {
                    if this.wardrove_player() != player {
                        return;
                    }
                    match result {
                        Ok(Ok(Some(paths))) => {
                            if let Some(path) = paths.into_iter().next() {
                                this.wardrove_action(Some(Change::Import(path, model)), cx);
                            }
                        }
                        Ok(Ok(None)) => return,
                        _ => this.wardrove.error = Some(
                            tr("Could not open the file picker. Drop a PNG on the import button.")
                                .into(),
                        ),
                    }
                    cx.notify();
                });
        })
        .detach();
    }

    fn confirm_texture(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        if self.wardrove.busy {
            return;
        }
        let player = self.wardrove_player().to_owned();
        let (title, action) = if matches!(change, Change::Remove(_)) {
            (
                tr("Remove this texture from the Helium library?"),
                tr("Remove"),
            )
        } else {
            (tr("Change your official Minecraft profile?"), tr("Apply"))
        };
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            title,
            None,
            &[tr("Cancel"), action],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if matches!(answer.await, Ok(1)) {
                let _ = this.update(cx, |this, cx| {
                    if this.wardrove_player() == player {
                        this.wardrove_action(Some(change), cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn wardrove_page(&mut self, cx: &mut Context<Self>) -> Div {
        use account::session::State;
        let t = self.theme;
        let current = self.wardrove.loaded_for.as_deref() == Some(self.wardrove_player());
        if !current && !self.wardrove.busy {
            self.wardrove = Wardrove::default();
            self.wardrove_action(None, cx);
        }
        let mut page = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .gap(px(14.))
            .child(page_header(
                "Wardrobe",
                "Skins and capes for the selected player",
                &t,
            ));
        if self.wardrove.busy && !current {
            return page.child(quiet_note(tr("Loading…"), &t));
        }
        let online = self.accounts.offline_account().is_none()
            && self.accounts.selected().is_some_and(|a| {
                self.auth_status
                    .get(&a.uuid)
                    .is_some_and(|s| matches!(s.state, State::Ready | State::NeedsRefresh))
            });
        let name = self
            .accounts
            .playing()
            .map_or_else(|| tr("Local player").to_owned(), |a| a.name.clone());
        let actions = || div().flex().items_center().flex_wrap().gap(px(8.));
        let mut imports = actions();
        for (key, label, model) in [
            ("ward-classic", "Add classic skin", Model::Classic),
            ("ward-slim", "Add slim skin", Model::Slim),
            ("ward-cape", "Add cape", Model::Cape),
        ] {
            imports = imports.child(
                button(key, label, Kind::Secondary, &t)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.choose_texture(model, cx)
                    }))
                    .drag_over::<ExternalPaths>(move |s, _, _, _| {
                        s.border_1().border_color(t.accent)
                    })
                    .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                        if let Some(path) = paths.paths().first() {
                            this.wardrove_action(Some(Change::Import(path.clone(), model)), cx);
                        }
                        cx.stop_propagation();
                    })),
            );
        }
        let guide = tr("Choose or drop a PNG on a button below. Skins are 64×64 or 64×32. Capes are 64×32. Maximum 64 KiB.");
        let mut profile = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(10.))
            .child(text(theme::HEADING).text_color(t.ink).child(name))
            .child(text(theme::CAPTION).text_color(t.muted).child(guide))
            .child(imports);
        if online {
            let mut capes = actions().child(
                button("ward-capes", "Load my Minecraft capes", Kind::Secondary, &t).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.wardrove_action(Some(Change::Capes(None)), cx)
                    }),
                ),
            );
            if let Some(data) = &self.wardrove.capes {
                let owned = data.as_array().map(Vec::as_slice).unwrap_or_default();
                if owned.is_empty() {
                    capes = capes.child(
                        text(theme::CAPTION)
                            .text_color(t.muted)
                            .child(tr("No Minecraft capes found.")),
                    );
                } else {
                    for (i, cape) in owned.iter().enumerate() {
                        let Some(id) = cape["id"].as_str().map(str::to_owned) else {
                            continue;
                        };
                        let label = cape["alias"].as_str().unwrap_or(tr("Cape")).to_owned();
                        if cape["state"] == "ACTIVE" {
                            capes = capes.child(
                                text(theme::UI)
                                    .text_color(t.success)
                                    .child(trf("Active · {cape}", &[("cape", &label)])),
                            );
                        } else {
                            capes = capes.child(
                                button(format!("ward-equip-{i}"), label, Kind::Secondary, &t)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.confirm_texture(
                                                Change::Capes(Some(id.clone())),
                                                window,
                                                cx,
                                            )
                                        },
                                    )),
                            );
                        }
                    }
                    capes = capes.child(
                        button("ward-no-cape", "Remove Minecraft cape", Kind::Ghost, &t).on_click(
                            cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.confirm_texture(Change::Capes(Some("none".into())), window, cx)
                            }),
                        ),
                    );
                }
            }
            profile = profile.child(capes);
        }
        page = page.child(
            plate(&t)
                .flex()
                .items_center()
                .gap(px(24.))
                .p(px(18.))
                .child(self.player_doll())
                .child(profile),
        );
        if let Some(on) = self.wardrove.presence {
            let (state, action) = if on {
                (tr("On"), tr("Hide my Helium badge"))
            } else {
                (tr("Off"), tr("Show my Helium badge"))
            };
            page = page.child(
                plate(&t)
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap(px(16.))
                    .p(px(14.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                text(theme::UI)
                                    .text_color(t.ink)
                                    .child(trf("Helium badge · {state}", &[("state", state)])),
                            )
                            .child(text(theme::CAPTION).text_color(t.muted).child(tr(
                                "Other Helium players see an H beside your name in the player list. Offline profiles show it too; it is not a Microsoft sign-in.",
                            ))),
                    )
                    .child(
                        button("ward-presence", action, Kind::Secondary, &t).on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.wardrove_presence(!on, cx)
                            }),
                        ),
                    ),
            );
        }
        if self.wardrove.busy {
            page = page.child(quiet_note(tr("Working…"), &t));
        } else if let Some(message) = &self.wardrove.message {
            page = page.child(text(theme::UI).text_color(t.success).child(message.clone()));
        }
        if let Some(error) = &self.wardrove.error {
            page = page.child(notice(error.clone(), &t));
        }
        if self.wardrove.items.is_empty() && !self.wardrove.busy {
            page = page.child(quiet_note(
                tr("Your library is empty. Add a skin or cape to get started."),
                &t,
            ));
        }
        for item in &self.wardrove.items {
            let model = item.model;
            let id = item.id.clone();
            let kind = match model {
                Model::Classic => "Classic skin",
                Model::Slim => "Slim skin",
                Model::Cape => "Cape",
            };
            let mut buttons = actions();
            if item.worn {
                let label = if model == Model::Cape {
                    "Reset Helium cape"
                } else {
                    "Reset Helium skin"
                };
                buttons = buttons
                    .child(text(theme::UI).text_color(t.success).child(tr("Wearing")))
                    .child(
                        button(format!("reset-{id}"), label, Kind::Secondary, &t).on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.wardrove_action(Some(Change::Reset(model)), cx)
                            }),
                        ),
                    );
            } else {
                let wear = id.clone();
                let remove = id.clone();
                buttons = buttons
                    .child(
                        button(format!("wear-{id}"), "Wear in Helium", Kind::Primary, &t).on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.wardrove_action(Some(Change::Wear(wear.clone())), cx)
                            }),
                        ),
                    )
                    .child(
                        button(format!("remove-{id}"), "Remove", Kind::Ghost, &t).on_click(
                            cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.confirm_texture(Change::Remove(remove.clone()), window, cx)
                            }),
                        ),
                    );
            }
            if online && model != Model::Cape {
                buttons = buttons.child(
                    button(
                        format!("official-{id}"),
                        "Set official Minecraft skin",
                        Kind::Secondary,
                        &t,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.confirm_texture(Change::SetOfficialSkin(id.clone()), window, cx)
                        },
                    )),
                );
            }
            page = page.child(
                plate(&t)
                    .flex()
                    .items_center()
                    .gap(px(20.))
                    .p(px(14.))
                    .child(
                        gpui::img(item.preview.clone())
                            .w(px(48.))
                            .h(px(96.))
                            .flex_none(),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .flex_1()
                            .gap(px(6.))
                            .child(
                                text(theme::UI)
                                    .text_color(t.ink)
                                    .truncate()
                                    .child(item.name.clone()),
                            )
                            .child(text(theme::CAPTION).text_color(t.muted).child(tr(kind)))
                            .child(buttons),
                    ),
            );
        }
        page
    }
}
