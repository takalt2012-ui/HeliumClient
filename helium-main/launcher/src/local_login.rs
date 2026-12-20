//! Launcher-only player names, separate from the Microsoft sign-in flow.
use super::*;

pub(super) struct LocalLogin {
    pub open: bool,
    name: line_edit::LineEdit,
    focus: FocusHandle,
    error: Option<String>,
}

impl LocalLogin {
    pub fn new(cx: &mut Context<Launcher>) -> Self {
        Self {
            open: false,
            name: line_edit::LineEdit::new(String::new(), 64, 22),
            focus: cx.focus_handle(),
            error: None,
        }
    }
}

impl Launcher {
    /// Local profiles can prepare installed files. Download permission is checked separately.
    pub(super) fn can_prepare_for_play(&self) -> Option<bool> {
        if self.accounts.local_player().is_some() || horizon_launcher::developer_offline::selected()
        {
            Some(true)
        } else {
            self.owner
        }
    }

    pub(super) fn offline_button(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        button(
            id,
            "Offline account (Cracked)",
            Kind::Secondary,
            &self.theme,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.cancel_sign_in();
            this.account_menu = false;
            this.local_login = LocalLogin::new(cx);
            this.local_login.open = true;
            window.focus(&this.local_login.focus, cx);
            cx.notify();
        }))
    }

    fn finish_local_login(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        if save {
            let mut accounts = Accounts::load();
            if let Err(e) = accounts
                .add_local(self.local_login.name.text())
                .and_then(|_| accounts.save())
            {
                self.local_login.error = Some(e);
                window.focus(&self.local_login.focus, cx);
                cx.notify();
                return;
            }
            self.accounts = accounts;
            self.close_owner_screen();
            self.client_error = None;
            self.load_profile_heads();
        }
        self.local_login.open = false;
        window.focus(&self.root_focus, cx);
        cx.notify();
    }

    pub(super) fn offline_dialog(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.theme;
        let focused = self.local_login.focus.is_focused(window);
        let field = div()
            .id("offline-username")
            .track_focus(&self.local_login.focus)
            .flex()
            .items_center()
            .h(px(46.))
            .px(px(14.))
            .rounded(px(8.))
            .bg(t.well)
            .border_1()
            .border_color(if focused { t.accent } else { t.outline })
            .cursor_text()
            .overflow_hidden()
            .child(line_edit::content(
                &self.local_login.name,
                &t,
                focused,
                false,
                false,
                tr("Player name"),
            ))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.local_login.focus, cx);
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                match line_edit::handle(&mut this.local_login.name, ev, cx) {
                    line_edit::Key::Pass => return,
                    line_edit::Key::Enter => this.finish_local_login(true, window, cx),
                    line_edit::Key::Escape => this.finish_local_login(false, window, cx),
                    line_edit::Key::Edited => this.local_login.error = None,
                    _ => {}
                }
                cx.stop_propagation();
                cx.notify();
            }));
        let field = line_edit::mouse(field, cx, |this| &mut this.local_login.name);
        let detail = tr("Play singleplayer or join offline servers. Helium can reuse Minecraft files that are already installed. Downloading Minecraft from Mojang needs a Microsoft account that owns Java Edition.");
        let hint =
            self.local_login.error.clone().unwrap_or_else(|| {
                tr("Use 3–16 letters (A–Z), numbers or underscores.").to_owned()
            });
        let color = if self.local_login.error.is_some() {
            t.danger
        } else {
            t.muted
        };
        let submit =
            button("offline-create", "Create account", Kind::Primary, &t).on_click(cx.listener(
                |this, _: &ClickEvent, window, cx| this.finish_local_login(true, window, cx),
            ));
        let cancel = button("offline-cancel", "Cancel", Kind::Ghost, &t).on_click(cx.listener(
            |this, _: &ClickEvent, window, cx| this.finish_local_login(false, window, cx),
        ));
        let card = div()
            .flex()
            .flex_col()
            .w(px(460.))
            .max_w_full()
            .gap(px(14.))
            .p(px(26.))
            .rounded(px(16.))
            .border_1()
            .border_color(t.rule)
            .bg(t.surface)
            .child(
                text(theme::HEADING)
                    .text_color(t.ink)
                    .child(tr("Create offline account")),
            )
            .child(text(theme::UI).text_color(t.muted).child(detail))
            .child(field)
            .child(text(theme::CAPTION).text_color(color).child(hint))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(submit)
                    .child(cancel),
            );
        div()
            .id("offline-dialog")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(20.))
            .bg(gpui::black().opacity(0.65))
            .occlude()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(card)
    }

    pub(super) fn local_rows(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .mt(px(12.))
            .items_start()
            .child(self.offline_button("settings-offline", cx));
        for player in self.accounts.local_profiles() {
            let id = player.uuid.clone();
            let selected = self.accounts.selected.as_deref() == Some(&id);
            let pick = id.clone();
            let row = div()
                .flex()
                .w_full()
                .items_center()
                .gap(px(8.))
                .child(text(theme::UI).text_color(t.ink).child(player.name.clone()))
                .child(
                    text(theme::CAPTION)
                        .text_color(t.muted)
                        .child(tr("Offline")),
                )
                .when(selected, |d| {
                    d.child(
                        text(theme::CAPTION)
                            .text_color(t.success)
                            .child(tr("Selected")),
                    )
                })
                .when(!selected, |d| {
                    d.child(
                        button(format!("local-use-{id}"), "Play as", Kind::Secondary, &t).on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.play_as(&pick);
                                cx.notify();
                            }),
                        ),
                    )
                })
                .child(
                    button(format!("local-forget-{id}"), "Remove", Kind::Ghost, &t).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let mut accounts = Accounts::load();
                            accounts.forget_local(&id);
                            match accounts.save() {
                                Ok(()) => this.accounts = accounts,
                                Err(e) => this.sign_in_state = Some(SignInState::Done(Err(e))),
                            }
                            cx.notify();
                        }),
                    ),
                );
            panel = panel.child(row);
        }
        panel.when(self.owner != Some(true), |panel| {
            panel.child(self.trial_options(cx))
        })
    }
}
