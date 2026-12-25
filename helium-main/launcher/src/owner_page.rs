//! The sign-in chooser offers an installed-game profile alongside Microsoft device login.
use super::*;

/// While the setup sheet is open the original preparation owns its slot, including
/// any queued Play or native build. Only a successful continuation may reuse it.
#[derive(Clone, PartialEq)]
pub(super) struct PendingSetup {
    pub player: String,
    version: String,
    tag: String,
}

impl PendingSetup {
    fn still_current(
        &self,
        player: Option<&account::Account>,
        queued: Option<&(String, String)>,
        selected: Option<&String>,
        instance: Option<&str>,
    ) -> bool {
        player.is_some_and(|a| a.uuid == self.player)
            && queued.is_none_or(|(tag, id)| {
                tag == &self.tag && selected == Some(tag) && instance == Some(id.as_str())
            })
    }
}

impl Launcher {
    fn setup_current(&self, setup: &PendingSetup) -> bool {
        setup.still_current(
            self.accounts.local_player(),
            self.play_when_prepared.as_ref(),
            self.selected(),
            self.selected_instance().map(|i| i.id.as_str()),
        )
    }

    pub(super) fn offer_setup(&mut self, player: String, version: String) {
        let Some(tag) = self.prepare_tag.clone() else {
            return;
        };
        let setup = PendingSetup {
            player,
            version,
            tag,
        };
        self.prepare_started = None;
        if !self.setup_current(&setup) {
            self.end_setup(
                &setup,
                tr("Your player or version changed. Start setup again."),
            );
            return;
        }
        self.cancel_sign_in();
        self.pending_setup = Some(setup);
        self.owner_screen_open = true;
    }

    fn end_setup(&mut self, setup: &PendingSetup, why: &str) {
        self.preparing = false;
        self.prepare_tag = None;
        self.play_when_prepared = None;
        self.start_next_install();
        self.native_look_again(Some(&backend::prepared_in(&setup.tag)), Some(why));
    }

    pub(super) fn resume_setup(&mut self, from: backend::MinecraftFrom) {
        let Some(setup) = self.pending_setup.take() else {
            return;
        };
        self.owner_screen_open = false;
        self.preparing = false;
        if self.setup_current(&setup) && self.prepare_version(setup.tag.clone(), from) {
            return;
        }
        let why =
            tr("Setup could not resume. Check the selected player and version and try again.");
        self.end_setup(&setup, why);
        self.prepare_error.get_or_insert_with(|| why.into());
    }

    fn owner_copy(&self) -> (String, String, String) {
        if let Some(setup) = &self.pending_setup {
            let player = self.accounts.local_player().map_or("", |a| a.name.as_str());
            return (
                trf("Set up Minecraft {version}", &[("version", &setup.version)]),
                tr("Sign in with a Microsoft account that owns Minecraft: Java Edition. Helium will download and verify the game files and install Java if needed.").into(),
                trf(
                    if self.play_when_prepared.is_some() {
                        "When setup finishes, you’ll play offline as {name}."
                    } else {
                        "Your offline player will stay selected as {name}."
                    },
                    &[("name", player)],
                ),
            );
        }
        (
            tr("Choose how to play").into(),
            tr("Sign in with Microsoft to download Minecraft and join authenticated servers.").into(),
            tr("Or create an offline account. Helium can reuse installed files; downloading Minecraft from Mojang needs a Microsoft account that owns Java Edition.").into(),
        )
    }

    fn owner_alternative(&self, state: Shown, cx: &mut Context<Self>) -> Option<Div> {
        if self.pending_setup.is_none() {
            return Some(div().child(self.offline_button("owner-offline", cx).mt(px(12.))));
        }
        matches!(state, Shown::Idle | Shown::Error(_)).then(|| {
            // A file dialog for the game's JAR (a folder dialog would not show it).
            div().mt(px(12.)).child(
                button(
                    "setup-jar",
                    "Choose a Minecraft JAR file…",
                    Kind::Secondary,
                    &self.theme,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.choose_jar(cx))),
            )
        })
    }

    /// Offer the trial before sign-in and after a failed ownership check. Keep
    /// device codes and active sign-in attempts free of competing download actions.
    fn owner_trial(&self, state: Shown, cx: &mut Context<Self>) -> Option<Div> {
        matches!(state, Shown::Idle | Shown::Error(_)).then(|| self.trial_options(cx))
    }

    pub(super) fn trial_options(&self, cx: &mut Context<Self>) -> Div {
        use horizon_launcher::minecraft_versions::TRIAL_PAGE;

        let t = self.theme;
        let details = button("trial-details", "Trial details", Kind::Ghost, &t)
            .on_click(|_, _, cx| cx.open_url(TRIAL_PAGE));
        // The Companion Mod download: built in, or as companion-mod.json sets it. It replaces the old
        // "Proceed with download" button; `download_trial_client_jar` stays below, unchanged.
        let companion = horizon_launcher::download_process::configured().map(|config| {
            let label = config.button.clone();
            button("companion-mod-download", label, Kind::Secondary, &t).on_click(cx.listener(
                move |_, _: &ClickEvent, _, _| {
                    std::thread::spawn(|| {
                        let Some(config) = horizon_launcher::download_process::configured() else {
                            return;
                        };
                        crate::glass_toast::say(trf(
                            "Downloading {name}…",
                            &[("name", &config.file_name)],
                        ));
                        match horizon_launcher::download_process::download(config) {
                            Ok(path) => crate::glass_toast::say(trf(
                                if config.sha256.is_empty() {
                                    "Saved {name} to your Downloads folder. It was not checked against a hash."
                                } else {
                                    "Saved {name} to your Downloads folder."
                                },
                                &[("name", &path.display().to_string())],
                            )),
                            Err(error) => crate::glass_toast::say(error),
                        }
                    });
                },
            ))
        });
        div()
            .w_full()
            .mt(px(14.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .children(companion)
                    .child(details),
            )
            .children(
                horizon_launcher::download_process::progress()
                    .map(|progress| self.download_bar(&progress)),
            )
            .children(
                horizon_launcher::download_process::problem().map(|problem| {
                    text(theme::CAPTION).text_color(t.muted).child(trf(
                        "Download JAR button is off: {problem}",
                        &[("problem", problem)],
                    ))
                }),
            )
            .children(
                horizon_launcher::download_process::configured()
                    .filter(|config| !config.description.is_empty())
                    .map(|config| {
                        text(theme::CAPTION)
                            .text_color(t.muted)
                            .child(config.description.clone())
                    }),
            )
    }

    /// The download's bar and what it says; it stays after the end, so nobody has to guess.
    fn download_bar(&self, progress: &horizon_launcher::download_process::Progress) -> Div {
        use horizon_launcher::download_process::Stage;
        let t = self.theme;
        let size = (progress.bytes / 1_000_000).to_string();
        let done = progress.done.to_string();
        let total = progress.total.to_string();
        let (said, color) = match &progress.finished {
            Some(Ok(path)) => (
                trf("Download finished. Saved to {name}", &[("name", path)]),
                t.ink,
            ),
            Some(Err(error)) => (trf("Download stopped: {error}", &[("error", error)]), t.ink),
            None => {
                let said = match progress.stage {
                    Stage::Listing => tr("Looking through the folder…").to_string(),
                    Stage::Files => trf(
                        "Downloading: {done} of {total} files, {size} MB. Don't close Helium.",
                        &[("done", &done), ("total", &total), ("size", &size)],
                    ),
                    Stage::Download if progress.total_bytes > 0 => trf(
                        "Downloading: {size} of {all} MB ({percent}%). Don't close Helium.",
                        &[
                            ("size", &size),
                            ("all", &(progress.total_bytes / 1_000_000).to_string()),
                            (
                                "percent",
                                &((progress.fraction() * 100.0) as u32).to_string(),
                            ),
                        ],
                    ),
                    Stage::Download => trf(
                        "Downloading: {size} MB. Don't close Helium.",
                        &[("size", &size)],
                    ),
                    Stage::Extract => trf(
                        "Unpacking: {done} of {total} files. Don't close Helium.",
                        &[("done", &done), ("total", &total)],
                    ),
                };
                (said, t.muted)
            }
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div().w_full().h(px(8.)).rounded(px(4.)).bg(t.rule).child(
                    div()
                        .h_full()
                        .rounded(px(4.))
                        .bg(t.ink)
                        .w(gpui::relative(progress.fraction())),
                ),
            )
            .child(text(theme::CAPTION).text_color(color).child(said))
    }

    fn owner_cancel_label(&self) -> &'static str {
        if self.pending_setup.is_some() {
            tr("Cancel")
        } else {
            tr("Not now")
        }
    }
}

impl Launcher {
    /// Whether the screen covers the window: no owner, and either Play was refused or the player
    /// hasn't read it yet. The data question comes first.
    pub(crate) fn asking_owner(&self) -> bool {
        (!horizon_launcher::developer_offline::selected() || sign_in_preview())
            && (self.owner_screen_open
                || sign_in_preview()
                || (self.owner == Some(false)
                    && self.accounts.local_player().is_none()
                    && !self.settings.owner_notice_seen))
            && !self.asking_consent()
            && self.opening.is_none()
    }

    /// Opens the screen and starts the sign-in on it; a sign-in already under way (its code on
    /// screen, or Microsoft still answering) is shown as it is, not started over.
    pub(crate) fn sign_in_to_play(&mut self) {
        self.owner_screen_open = true;
        let under_way = self.sign_in.is_some()
            && !matches!(self.sign_in_state, None | Some(SignInState::Done(_)));
        if !under_way {
            self.start_sign_in();
        }
    }

    /// Closes it; it comes back with the next refused Play.
    pub(super) fn close_owner_screen(&mut self) {
        self.cancel_sign_in();
        if let Some(setup) = self.pending_setup.take() {
            self.end_setup(&setup, tr("Setup cancelled."));
        }
        self.owner_screen_open = false;
        if !self.settings.owner_notice_seen {
            self.settings.owner_notice_seen = true;
            self.save_settings();
        }
    }

    pub(crate) fn owner_screen(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.theme;
        let n = t.night;
        let configured = account::client_id().is_some();
        // The screenshot preview shows a code without asking Microsoft for one.
        let state = match &self.sign_in_state {
            _ if sign_in_preview() => Shown::Code("https://www.microsoft.com/link", "K7Q-4MXR"),
            _ if !configured => Shown::Error(tr(account::NOT_CONFIGURED)),
            Some(SignInState::Starting) => Shown::Starting("Asking Microsoft…"),
            Some(SignInState::Working(phase)) => Shown::Starting(phase.label()),
            Some(SignInState::Code(code)) => Shown::Code(&code.verification_uri, &code.user_code),
            Some(SignInState::Done(Err(e))) => Shown::Error(e),
            Some(SignInState::Done(Ok(_))) | None => Shown::Idle,
        };
        if crate::glass_ui::on() {
            return self.glass_owner_screen(state, configured, cx);
        }
        let (title, first, second) = self.owner_copy();
        let line = |s: String, color: u32| {
            shell::text(theme::night::UI, shell::c(color))
                .relative()
                .child(s)
        };
        let mut body = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                shell::text(theme::night::CAPTION, shell::c(n.muted))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Helium Client").to_string()),
            )
            .child(
                shell::text(theme::night::TITLE, shell::c(n.ink))
                    .mb(px(4.))
                    .child(title),
            )
            .child(line(first, n.ink_soft))
            .child(line(second, n.ink_soft));
        let raised = || {
            div()
                .relative()
                .mt(px(10.))
                .p(px(18.))
                .rounded(px(theme::night::RADIUS_CONTROL))
                .bg(plate::alpha(n.card_hi, n.card_hi_alpha))
                .border_1()
                .border_color(plate::alpha(n.stroke, n.stroke_alpha))
        };
        body = match state {
            Shown::Code(uri, user_code) => {
                let copy = user_code.to_string();
                let (private_uri, link_uri, other_uri) =
                    (uri.to_string(), uri.to_string(), uri.to_string());
                body.child(
                    raised()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    shell::text(theme::night::CAPTION, shell::c(n.ink_soft)).child(
                                        trf(
                                            "Open {link} in your browser and enter this code:",
                                            // The page as the player would type it.
                                            &[("link", short_link(uri))],
                                        ),
                                    ),
                                )
                                .child(
                                    div()
                                        .font_family(theme::MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_size(px(30.))
                                        .line_height(px(38.))
                                        .text_color(shell::c(n.ink))
                                        .child(user_code.to_string()),
                                ),
                        )
                        .child(
                            shell::action("owner-copy", shell::Action::Raised, &t)
                                .child(shell::label(tr("Copy code").to_string()))
                                .on_click(move |_, _, cx| {
                                    copy_to_clipboard(
                                        cx,
                                        gpui::ClipboardItem::new_string(copy.clone()),
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .mt(px(8.))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(4.))
                        .when(!microsoft::has_private_window(), |col| {
                            col.child(shell::text(theme::night::CAPTION, shell::c(n.muted)).child(
                                tr("Open this link in a private window to pick another account."),
                            ))
                        })
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(8.))
                                .child(if microsoft::has_private_window() {
                                    shell::action("owner-private", shell::Action::Quiet, &t)
                                        .child(shell::label(tr("Open in private window")))
                                        .on_click(move |_, _, cx| {
                                            microsoft::open_private(&private_uri, cx)
                                        })
                                } else {
                                    shell::action("owner-copy-link", shell::Action::Quiet, &t)
                                        .child(shell::label(tr("Copy link")))
                                        .on_click(move |_, _, cx| {
                                            copy_to_clipboard(
                                                cx,
                                                gpui::ClipboardItem::new_string(link_uri.clone()),
                                            )
                                        })
                                })
                                .child(
                                    shell::action("owner-other", shell::Action::Quiet, &t)
                                        .child(shell::label(tr(
                                            "Use a different Microsoft account",
                                        )))
                                        .on_click(move |_, _, cx| {
                                            microsoft::use_different_account(&other_uri, cx)
                                        }),
                                ),
                        ),
                )
            }
            Shown::Starting(what) => body.child(raised().child(
                shell::text(theme::night::UI, shell::c(n.ink_soft)).child(tr(what).to_string()),
            )),
            Shown::Error(e) => body.child(
                raised()
                    .child(shell::text(theme::night::UI, shell::c(n.danger)).child(e.to_string())),
            ),
            Shown::Idle => body,
        };
        let main = match state {
            Shown::Code(uri, _) => {
                let uri = uri.to_string();
                Some(
                    shell::action("owner-open", shell::Action::Main, &t)
                        .child(shell::label(tr("Open link").to_string()))
                        .on_click(move |_, _, cx| cx.open_url(&uri)),
                )
            }
            Shown::Starting(_) => None,
            Shown::Error(_) if !configured => None,
            _ => Some(
                microsoft::sign_in_button("owner-sign-in", &t).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.sign_in_to_play();
                        cx.notify();
                    },
                )),
            ),
        };
        let waiting = matches!(state, Shown::Code(..)).then(|| {
            shell::text(theme::night::CAPTION, shell::c(n.muted))
                .relative()
                .child(tr("Waiting for Microsoft… the window goes on by itself.").to_string())
        });
        let answers = div()
            .relative()
            .flex()
            .items_center()
            .gap(px(10.))
            .mt(px(14.))
            .children(main)
            .child(
                shell::action("owner-later", shell::Action::Quiet, &t)
                    .child(shell::label(self.owner_cancel_label().to_string()))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.close_owner_screen();
                        cx.notify();
                    })),
            );
        // Opaque: it sits over the page's content, not over the bare sky.
        let card = plate::cut(
            theme::night::PIXEL_CORNER,
            2,
            Some(plate::alpha(n.card, 0.98)),
            Some((plate::alpha(n.stroke, 2. * n.stroke_alpha), 1.)),
        )
        .flex()
        .flex_col()
        .gap(px(8.))
        // A set width: text measured at it wraps where it is drawn.
        .w(px(560.))
        .max_w_full()
        .p(px(32.))
        .child(body)
        .child(answers)
        .children(self.owner_alternative(state, cx))
        .children(self.owner_trial(state, cx))
        .children(waiting);
        // The sky stays behind, dimmed: the sheet is over the launcher, not instead of it.
        div()
            .id("owner-gate")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(32.))
            .py(px(24.))
            .bg(plate::alpha(n.page, 0.8))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .occlude()
            .child(card)
    }

    /// The screen in the glass look: a dialog plate over the dimmed, blurred launcher (the
    /// mockup's modals), its Sign in the Account card's white Microsoft button, its code in the
    /// card's inner panel.
    fn glass_owner_screen(
        &self,
        state: Shown,
        configured: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        use crate::glass_ui::{self as ui, white};
        use horizon_theme::glass::{ink, radius};
        let t = self.theme;
        let (title, first, second) = self.owner_copy();
        let panel = || {
            div()
                .mt(px(20.))
                .p(px(20.))
                .rounded(px(radius::POPOVER))
                .bg(white(0.045))
        };
        let mut card = ui::dialog_plate(radius::MODAL)
            .id("owner-card")
            .occlude()
            .flex()
            .flex_col()
            // A set width: text measured at it wraps where it is drawn.
            .w(px(560.))
            .max_w_full()
            .p(px(32.))
            .child(ui::text(13., FontWeight::MEDIUM, ink::QUIET).child(tr("Helium Client")))
            .child(
                div()
                    .mt(px(8.))
                    .font_family(horizon_theme::glass::DISPLAY_FONT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(28.))
                    .line_height(px(35.))
                    .text_color(white(ink::FULL))
                    .child(title),
            )
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(ui::text(14., FontWeight::NORMAL, ink::BODY).child(first))
                    .child(ui::text(14., FontWeight::NORMAL, ink::BODY).child(second)),
            );
        card = match state {
            Shown::Code(uri, user_code) => {
                let copy = user_code.to_string();
                let (private_uri, link_uri, other_uri) =
                    (uri.to_string(), uri.to_string(), uri.to_string());
                card.child(
                    panel()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(ui::text(13., FontWeight::NORMAL, ink::NOTE).child(trf(
                                    "Open {link} in your browser and enter this code:",
                                    &[("link", short_link(uri))],
                                )))
                                .child(
                                    div()
                                        .font_family(theme::MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_size(px(30.))
                                        .line_height(px(38.))
                                        .text_color(white(ink::FULL))
                                        .child(user_code.to_string()),
                                ),
                        )
                        .child(ui::quiet("owner-copy", tr("Copy code"), 36., &t).on_click(
                            move |_, _, cx| {
                                copy_to_clipboard(cx, gpui::ClipboardItem::new_string(copy.clone()))
                            },
                        )),
                )
                .child(
                    div()
                        .mt(px(8.))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(4.))
                        .when(!microsoft::has_private_window(), |col| {
                            col.child(ui::text(13., FontWeight::NORMAL, ink::QUIET).child(tr(
                                "Open this link in a private window to pick another account.",
                            )))
                        })
                        .child(
                            // Flush with the code's panel: the buttons share its width.
                            div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .gap(px(8.))
                                .child(if microsoft::has_private_window() {
                                    ui::quiet(
                                        "owner-private",
                                        tr("Open in private window"),
                                        32.,
                                        &t,
                                    )
                                    .flex_grow_1()
                                    .on_click(
                                        move |_, _, cx| microsoft::open_private(&private_uri, cx),
                                    )
                                } else {
                                    ui::quiet("owner-copy-link", tr("Copy link"), 32., &t)
                                        .flex_grow_1()
                                        .on_click(move |_, _, cx| {
                                            copy_to_clipboard(
                                                cx,
                                                gpui::ClipboardItem::new_string(link_uri.clone()),
                                            )
                                        })
                                })
                                .child(
                                    ui::quiet(
                                        "owner-other",
                                        tr("Use a different Microsoft account"),
                                        32.,
                                        &t,
                                    )
                                    .flex_grow_1()
                                    .on_click(
                                        move |_, _, cx| {
                                            microsoft::use_different_account(&other_uri, cx)
                                        },
                                    ),
                                ),
                        ),
                )
            }
            Shown::Starting(what) => card
                .child(panel().child(ui::text(14., FontWeight::NORMAL, ink::BODY).child(tr(what)))),
            Shown::Error(e) => card.child(
                panel().child(
                    ui::text(14., FontWeight::NORMAL, ink::FULL)
                        .text_color(ui::color(horizon_theme::glass::DANGER))
                        .child(e.to_string()),
                ),
            ),
            Shown::Idle => card,
        };
        let main: Option<AnyElement> = match state {
            Shown::Code(uri, _) => {
                let uri = uri.to_string();
                Some(
                    ui::button(
                        "owner-open".into(),
                        tr("Open link").into(),
                        Kind::Primary,
                        &t,
                    )
                    .h(px(44.))
                    .px(px(24.))
                    .on_click(move |_, _, cx| cx.open_url(&uri))
                    .into_any_element(),
                )
            }
            Shown::Starting(_) => None,
            Shown::Error(_) if !configured => None,
            _ => Some(
                keyboard(
                    div()
                        .id("owner-sign-in")
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .h(px(44.))
                        .px(px(20.))
                        .rounded(px(radius::ROW))
                        .bg(gpui::white())
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .font_family(horizon_theme::glass::FONT)
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::rgb(horizon_theme::glass::ON_LIGHT))
                        .child(microsoft::logo(18.))
                        .child(tr("Sign in with Microsoft")),
                    &t,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.sign_in_to_play();
                    cx.notify();
                }))
                .into_any_element(),
            ),
        };
        let later = ui::button(
            "owner-later".into(),
            self.owner_cancel_label().into(),
            Kind::Ghost,
            &t,
        )
        .h(px(44.))
        .px(px(20.))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.close_owner_screen();
            cx.notify();
        }));
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mt(px(24.))
                .children(main)
                .child(later),
        );
        card = card
            .children(self.owner_alternative(state, cx))
            .children(self.owner_trial(state, cx));
        if matches!(state, Shown::Code(..)) {
            card = card.child(
                ui::text(13., FontWeight::NORMAL, ink::QUIET)
                    .mt(px(12.))
                    .child(tr("Waiting for Microsoft… the window goes on by itself.")),
            );
        }
        div()
            .id("owner-gate")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .occlude()
            .child(ui::scrim_backdrop())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(ui::scrim()),
            )
            .child(card)
    }
}

/// Downloads the Minecraft 26.4 client JAR from Prism metadata and verifies
/// its SHA-1 checksum before saving it in the user's Downloads folder.
/// No button calls it since the Companion Mod button replaced "Proceed with download"; it is
/// kept whole for when it is wanted again.
#[allow(dead_code)]
fn download_trial_client_jar() -> Result<std::path::PathBuf, String> {
    use serde::Deserialize;
    use sha1::{Digest, Sha1};
    use std::fs::{self, File};
    use std::io::{Read, Write};

    #[derive(Deserialize)]
    struct PrismVersionMeta {
        #[serde(rename = "mainJar")]
        main_jar: PrismMainJar,
    }

    #[derive(Deserialize)]
    struct PrismMainJar {
        downloads: PrismDownloads,
    }

    #[derive(Deserialize)]
    struct PrismDownloads {
        artifact: PrismArtifact,
    }

    #[derive(Deserialize)]
    struct PrismArtifact {
        url: String,
        sha1: String,
    }

    const VERSION: &str = "26.4";
    const METADATA_URL: &str = "https://meta.prismlauncher.org/v1/net.minecraft/26.4.json";
    const FILE_NAME: &str = "26.4-client.jar";

    let metadata_response = ureq::get(METADATA_URL)
        .call()
        .map_err(|error| format!("Could not fetch Prism metadata: {error}"))?;

    let metadata: PrismVersionMeta = metadata_response
        .into_json()
        .map_err(|error| format!("Could not parse Prism metadata: {error}"))?;

    let artifact = metadata.main_jar.downloads.artifact;

    if artifact.sha1.len() != 40 || !artifact.sha1.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Prism metadata contained an invalid SHA-1 checksum".into());
    }

    let downloads =
        dirs::download_dir().ok_or_else(|| "Could not locate the Downloads folder".to_string())?;

    fs::create_dir_all(&downloads)
        .map_err(|error| format!("Could not create Downloads folder: {error}"))?;

    let destination = downloads.join(FILE_NAME);
    let partial = downloads.join(format!("{FILE_NAME}.part"));
    let _ = fs::remove_file(&partial);

    let result = (|| -> Result<(), String> {
        let response = ureq::get(&artifact.url)
            .call()
            .map_err(|error| format!("Could not download Minecraft {VERSION}: {error}"))?;

        let mut reader = response.into_reader();
        let mut file = File::create(&partial)
            .map_err(|error| format!("Could not create temporary JAR: {error}"))?;

        let mut hasher = Sha1::new();
        let mut buffer = [0u8; 64 * 1024];

        loop {
            let count = reader
                .read(&mut buffer)
                .map_err(|error| format!("Could not read downloaded JAR: {error}"))?;

            if count == 0 {
                break;
            }

            file.write_all(&buffer[..count])
                .map_err(|error| format!("Could not write downloaded JAR: {error}"))?;

            hasher.update(&buffer[..count]);
        }

        file.flush()
            .map_err(|error| format!("Could not finish writing JAR: {error}"))?;

        let actual_sha1 = format!("{:x}", hasher.finalize());

        if !actual_sha1.eq_ignore_ascii_case(&artifact.sha1) {
            return Err(format!(
                "Minecraft JAR checksum mismatch: expected {}, got {}",
                artifact.sha1, actual_sha1
            ));
        }

        if destination.exists() {
            fs::remove_file(&destination)
                .map_err(|error| format!("Could not replace existing JAR: {error}"))?;
        }

        fs::rename(&partial, &destination)
            .map_err(|error| format!("Could not save verified JAR: {error}"))?;

        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }

    result.map(|()| destination)
}

/// What the sheet shows of the sign-in.
#[derive(Clone, Copy)]
enum Shown<'a> {
    Idle,
    /// What the sign-in is doing.
    Starting(&'static str),
    /// The page and the code to enter there.
    Code(&'a str, &'a str),
    Error(&'a str),
}

/// `HORIZON_LAUNCHER_PAGE=sign-in` opens the sheet with a made-up code, for screenshots: nothing
/// asks Microsoft, and the gate itself is as it was (no account, no Play).
pub(super) fn sign_in_preview() -> bool {
    static PREVIEW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PREVIEW.get_or_init(|| std::env::var("HORIZON_LAUNCHER_PAGE").as_deref() == Ok("sign-in"))
}

/// `https://www.microsoft.com/link` as `microsoft.com/link`.
fn short_link(uri: &str) -> &str {
    let uri = uri
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    uri.strip_prefix("www.").unwrap_or(uri)
}

#[cfg(test)]
mod tests {
    #[test]
    fn links_are_shown_as_typed() {
        assert_eq!(
            super::short_link("https://www.microsoft.com/link"),
            "microsoft.com/link"
        );
        assert_eq!(
            super::short_link("https://login.live.com/oauth20_remoteconnect.srf"),
            "login.live.com/oauth20_remoteconnect.srf"
        );
    }
}

#[cfg(test)]
mod setup_tests {
    use super::*;

    #[test]
    fn only_resume_play_for_the_same_player_version_and_instance() {
        let mut accounts = Accounts::default();
        accounts.add_local("Alex").unwrap();
        let setup = PendingSetup {
            player: accounts.local_player().unwrap().uuid.clone(),
            version: "26.4".into(),
            tag: "helium-26.4".into(),
        };
        let play = (setup.tag.clone(), "world".to_string());
        let valid = |a: &Accounts, tag: &String, instance: &str| {
            setup.still_current(a.local_player(), Some(&play), Some(tag), Some(instance))
        };
        assert!(valid(&accounts, &setup.tag, "world"));
        assert!(!valid(&accounts, &setup.tag, "another"));
        assert!(!valid(&accounts, &"old".into(), "world"));
        // Preparation alone doesn't depend on an active Play target.
        assert!(setup.still_current(accounts.local_player(), None, None, None));
        accounts.add_local("Steve").unwrap();
        assert!(!valid(&accounts, &setup.tag, "world"));
        assert!(!setup.still_current(None, None, None, None));
    }
}
