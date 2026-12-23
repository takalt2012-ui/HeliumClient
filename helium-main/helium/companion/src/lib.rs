mod camera;
mod chat;
mod chat_actions;
mod hotbar;
mod item_tracker;
mod items;
mod kill_sound;
mod location;
mod markers;
mod nearby;
mod outline;
mod party;
mod party_markers;
mod quick_text;
mod quickplay;
mod screens;
mod tiers;
mod tracker;
mod zoom;

use markers::Markers;
use mod_api::client::widgets::{Outcome, Widgets};
use mod_api::*;
use party::Link;
use screens::{Page, Screen as CompanionScreen};
use std::{collections::BTreeSet, sync::Mutex};

const ID: &str = "helium_companion";
const SETTINGS: &[(&str, bool)] = &[
    ("block", true),
    ("entity", true),
    ("direction", false),
    ("world_clock", false),
    ("day_count", false),
    ("height_limit", false),
    ("view_angles", false),
    ("momentum", false),
    ("healing_count", false),
    ("minimap", false),
    ("map_round", true),
    ("map_rotate", false),
    ("saturation", false),
    ("ping", true),
    ("tiers", false),
    ("death", false),
    ("light", false),
    ("ride_view", false),
    ("quiet_recipes", false),
    ("quiet_tutorials", false),
    ("player_model", false),
    ("inventory_count", false),
    ("item_tracker", false),
    ("chat_actions", false),
    ("kill_sound", false),
    ("combat_stats", false),
    ("totem_count", false),
    ("container_preview", false),
    ("item_details", false),
    ("locator_players", false),
    ("party_pings", true),
    ("reduce_loud", false),
    ("quiet_weather", false),
    ("quiet_portals", false),
    ("quiet_caves", false),
    ("target_outline", false),
    ("mount_motion", false),
    ("frame_stats", false),
    ("attack_charge", false),
];

#[derive(Default)]
struct State {
    last_poll: u64,
    item_tracker: item_tracker::ItemTracker,
    combat_stats: kill_sound::CombatStats,
    height_grid: Option<([i32; 3], i32)>,
    last_settings: Option<u64>,
    enabled: BTreeSet<&'static str>,
    camera: camera::Perspective,
    target_outline: Option<u32>,
    outline_color: u32,
    species: outline::Species,
    hand_animation: usize,
    zoom: zoom::Session,
    map: Option<Minimap>,
    hotbar: hotbar::Hotbar,
    quick_text: quick_text::QuickText,
    chat_actions: chat_actions::ChatActions,
    labels: Vec<String>,
    tiers: tiers::Tiers,
    started: Option<u64>,
    elapsed: u64,
    markers: Markers,
    location: location::Location,
    link: Option<Link>,
    open_page: Option<Page>,
    page: Page,
    screen: Option<CompanionScreen>,
    screen_size: [f32; 2],
    action: Option<screens::Action>,
}

#[derive(Default)]
struct Companion(Mutex<State>);

fn notice(host: &mut dyn ClientHost, key: &str) {
    let _ = host.chat_line(Text::translate(key, vec![]));
}

impl State {
    fn update_hud(&mut self, host: &dyn ClientHost, now: u64) {
        if self
            .last_settings
            .is_none_or(|last| now.saturating_sub(last) >= 1000)
        {
            self.last_settings = Some(now);
            self.enabled.clear();
            for &(key, fallback) in SETTINGS {
                if host.setting_bool(key).unwrap_or(fallback) {
                    self.enabled.insert(key);
                }
            }
            self.hand_animation = host.setting_choice("hand_animation").unwrap_or(0) as usize;
            if self.enabled.contains("target_outline") {
                self.species.load(host);
            }
            self.outline_color = match host.setting_choice("outline_color").unwrap_or(0) {
                1 => 0xFFB347,
                2 => 0xFFFFFF,
                _ => 0xA98AFF,
            };
            self.map = self.enabled.contains("minimap").then(|| Minimap {
                corner: match host.setting_choice("map_corner").unwrap_or(1) {
                    0 => Corner::TopLeft,
                    2 => Corner::BottomLeft,
                    3 => Corner::BottomRight,
                    _ => Corner::TopRight,
                },
                size: host.setting_f64("map_size").unwrap_or(64.) as f32,
                blocks_per_pixel: host.setting_f64("map_scale").unwrap_or(2.) as f32,
                rotate: self.enabled.contains("map_rotate"),
                round: self.enabled.contains("map_round"),
            });
        }
        self.labels.clear();
        let block = self.enabled.contains("block");
        let entity_info = self.enabled.contains("entity");
        let direction = self.enabled.contains("direction");
        let saturation = self.enabled.contains("saturation");
        let light = self.enabled.contains("light");
        if block || entity_info {
            match host.crosshair_target() {
                Some(CrosshairTarget::Block { pos, .. }) if block => {
                    if let Some(key) = host.lit_block_name([pos.x, pos.y, pos.z]) {
                        let id = key.id(host);
                        let label = host
                            .translate(&format!("block.{}", id.replace(':', ".")))
                            .unwrap_or(id);
                        self.labels
                            .push(format!("{label}  ({}, {}, {})", pos.x, pos.y, pos.z));
                    }
                }
                Some(CrosshairTarget::Entity { entity, .. }) if entity_info => {
                    if let Some(kind) = entity.kind(host) {
                        let id = kind.id(host);
                        let label = host
                            .translate(&format!("entity.{}", id.replace(':', ".")))
                            .unwrap_or(id);
                        self.labels.push(label);
                    }
                }
                _ => {}
            }
        }
        let angles = self.enabled.contains("view_angles");
        let momentum = self.enabled.contains("momentum");
        if (direction || saturation || light || angles || momentum)
            && let Some(player) = host.local_player()
        {
            if light
                && let (Some(level), Some(pos)) = (
                    player.entity().level(host),
                    player.entity().block_position(host),
                )
                && let (Some(block), Some(sky)) = (
                    level.brightness(host, LightLayer::Block, pos),
                    level.brightness(host, LightLayer::Sky, pos),
                )
            {
                let label = host.translate("helium_companion.light").unwrap_or_default();
                self.labels.push(format!("{label}  {block} / {sky}"));
            }
            if angles && let Some([yaw, pitch]) = player.entity().rotation(host) {
                let label = host
                    .translate("helium_companion.view_angles")
                    .unwrap_or_default();
                let yaw = (yaw + 180.).rem_euclid(360.) - 180.;
                self.labels
                    .push(format!("{label}  {yaw:.1}° / {pitch:.1}°"));
            }
            if momentum && let Some([x, y, z]) = player.entity().velocity(host) {
                let label = host
                    .translate("helium_companion.momentum")
                    .unwrap_or_default();
                self.labels.push(format!(
                    "{label}  X {:.1}  Y {:.1}  Z {:.1} m/s",
                    x * 20.,
                    y * 20.,
                    z * 20.
                ));
            }
            if direction && let Some([yaw, _]) = player.entity().rotation(host) {
                let bearing = (yaw + 180.).rem_euclid(360.);
                let direction = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"]
                    [((bearing / 45.).round() as usize) % 8];
                self.labels.push(format!("{direction}  {bearing:.0}°"));
            }
            if saturation && let Some(food) = player.food(host) {
                let label = host.translate("helium_companion.food").unwrap_or_default();
                self.labels.push(format!("{label}  {:.1}", food.saturation));
            }
        }
        self.height_grid = None;
        if self.enabled.contains("height_limit")
            && let Some(player) = host.local_player()
        {
            let entity = player.entity();
            if let Some([x, y, z]) = entity.block_position(host)
                && let Some((min_y, height)) =
                    entity.level(host).and_then(|level| level.height(host))
            {
                let ceiling = min_y.saturating_add(height);
                let last = ceiling.saturating_sub(1);
                let label = host
                    .translate("helium_companion.height_limit")
                    .unwrap_or_default();
                self.labels.push(format!(
                    "{label}  Y {last}  ({:+})",
                    last.saturating_sub(y)
                ));
                if y.abs_diff(ceiling) <= 8 {
                    let radius =
                        host.setting_f64("height_range").unwrap_or(4.).clamp(1., 8.) as i32;
                    self.height_grid = Some(([x, ceiling, z], radius));
                }
            }
        }
        if self.enabled.contains("day_count")
            && let Some(clock) = host.clock()
        {
            let label = host
                .translate("helium_companion.day_count")
                .unwrap_or_default();
            self.labels
                .push(format!("{label}  {}", clock.day_time.div_euclid(24000)));
        }
        if self.enabled.contains("world_clock")
            && let Some(clock) = host.clock()
        {
            let ticks = (clock.day_time.rem_euclid(24000) + 6000) % 24000;
            let label = host
                .translate("helium_companion.world_clock")
                .unwrap_or_default();
            self.labels.push(format!(
                "{label}  {:02}:{:02}",
                ticks / 1000,
                ticks % 1000 * 60 / 1000
            ));
        }
        if self.enabled.contains("inventory_count")
            || self.enabled.contains("totem_count")
            || self.enabled.contains("healing_count")
        {
            items::counts(
                host,
                self.enabled.contains("inventory_count"),
                self.enabled.contains("totem_count"),
                self.enabled.contains("healing_count"),
                &mut self.labels,
            );
        }
        if self.enabled.contains("combat_stats") {
            let stats = &self.combat_stats;
            let title = host
                .translate("helium_companion.combat_stats")
                .unwrap_or_default();
            self.labels.push(format!(
                "{title}  {} / {} / {}",
                stats.kills, stats.deaths, stats.streak
            ));
        }
        if self.enabled.contains("item_tracker") {
            // A stack held on an inventory screen's cursor is not a loss.
            if host.playing() {
                self.item_tracker.sample(host, now, &mut self.labels);
            }
        } else {
            self.item_tracker = item_tracker::ItemTracker::default();
        }
        if self.enabled.contains("locator_players") {
            tracker::update(host, &mut self.labels);
        }
        if self.enabled.contains("frame_stats")
            && let Some(stats) = host.client_session().client_frame_stats()
            && let Some(ns) = stats.frame_time_ns
        {
            self.labels.push(format!(
                "{:.0} FPS  {:.1} ms",
                stats.fps,
                ns as f64 / 1_000_000.
            ));
        }
        if self.enabled.contains("mount_motion")
            && let Some(mount) = host.local_player().and_then(|p| p.entity().vehicle(host))
            && let Some([vx, _, vz]) = mount.velocity(host)
        {
            self.labels
                .push(format!("Mount  {:.1} m/s", vx.hypot(vz) * 20.));
        }
        self.markers.update(host, self.enabled.contains("death"));
        if let Some(label) = &self.location.label {
            self.labels.push(label.clone());
        }
    }
}

impl Companion {
    fn input(&self, host: &dyn ClientHost, action: impl FnOnce(&mut Widgets) -> Outcome) -> Flow {
        if host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        let Some(screen) = &mut state.screen else {
            return Flow::Continue;
        };
        let (outcome, selection) = screen.input(action);
        if selection.is_some() {
            state.action = selection;
        }
        if outcome.handled() {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }
}

#[mod_api::horizon_mod]
impl Hooks for Companion {
    fn register(&self, reg: &mut dyn Registrar, _: &RegistrationContext) {
        for (name, default) in [
            ("zoom", "key.keyboard.c"),
            ("party", "key.keyboard.unknown"),
            ("ping_party", "key.keyboard.unknown"),
            ("keys", "key.keyboard.unknown"),
            ("snap", "key.keyboard.unknown"),
            ("timer", "key.keyboard.unknown"),
            ("quickplay", "key.keyboard.unknown"),
            ("hypixel_location", "key.keyboard.unknown"),
        ]
        .into_iter()
        .chain(quick_text::KEYS.map(|key| (key, "key.keyboard.unknown")))
        {
            let _ = reg.register_key_mapping(
                KeyRegistration::new(name, default)
                    .context(KeyConflictContext::InGame)
                    .label(&format!("{ID}.key.{name}")),
            );
        }
        let _ = reg.register_setting(SettingSpec::range(
            "zoom_factor",
            format!("{ID}.zoom_factor"),
            2.,
            10.,
            1.,
            4.,
        ));
        for (key, min, max, step, default) in [
            ("zoom_sensitivity", 0.1, 1.0, 0.1, 1.0),
            ("item_tracker_duration", 0.1, 30., 0.1, 5.),
            ("kill_sound_volume", 0., 1., 0.1, 0.7),
            ("height_range", 1., 8., 1., 4.),
            ("map_size", 64., 128., 32., 64.),
            ("map_scale", 0.5, 4., 0.5, 2.),
        ] {
            let _ = reg.register_setting(SettingSpec::range(
                key,
                format!("{ID}.{key}"),
                min,
                max,
                step,
                default,
            ));
        }
        let _ = reg.register_setting(SettingSpec::choice(
            "map_corner",
            format!("{ID}.map_corner"),
            ["top_left", "top_right", "bottom_left", "bottom_right"].map(|s| format!("{ID}.{s}")),
            1,
        ));
        let _ = reg.register_setting(SettingSpec::choice(
            "hand_animation",
            format!("{ID}.hand_animation"),
            ["default", "short_swing", "sweep", "lowered"].map(|name| format!("{ID}.pose_{name}")),
            0,
        ));
        let _ = reg.register_setting(SettingSpec::choice(
            "outline_color",
            format!("{ID}.outline_color"),
            ["violet", "amber", "white"].map(|s| format!("{ID}.{s}")),
            0,
        ));
        let _ = reg.register_setting(SettingSpec::choice(
            "kill_sound_tone",
            format!("{ID}.kill_sound_tone"),
            ["arrow", "bell", "orb"].map(|s| format!("{ID}.kill_{s}")),
            0,
        ));
        for (key, default) in [
            ("zoom_toggle", false),
            ("zoom_wheel", true),
            ("zoom_smooth", true),
        ] {
            let _ = reg.register_setting(SettingSpec::toggle(key, format!("{ID}.{key}"), default));
        }
        for &(key, default) in SETTINGS {
            let _ = reg.register_setting(SettingSpec::toggle(key, format!("{ID}.{key}"), default));
        }
    }

    fn minimap(&self, _: &dyn ClientHost, _: &mut MinimapEvent) -> Option<Minimap> {
        self.0.lock().unwrap().map
    }

    fn zoom(&self, host: &dyn ClientHost, _: &mut ZoomEvent) -> Option<Zoom> {
        let mut state = self.0.lock().unwrap();
        if !host.playing() {
            state.zoom = zoom::Session::default();
            return None;
        }
        if !state.zoom.active(
            host.setting_bool("zoom_toggle").unwrap_or(false),
            host.is_down(ID, "zoom"),
        ) {
            return None;
        }
        let factor = state
            .zoom
            .factor(host.setting_f64("zoom_factor").unwrap_or(4.).clamp(2., 10.) as f32);
        Some(Zoom {
            factor,
            smooth: host.setting_bool("zoom_smooth").unwrap_or(true),
            turn: host.setting_f64("zoom_sensitivity").unwrap_or(1.) as f32 / factor,
        })
    }

    fn mouse_scrolling(&self, host: &mut dyn ClientHost, event: &mut MouseScrollingEvent) -> Flow {
        let mut state = self.0.lock().unwrap();
        if event.scroll[1] == 0.0
            || !host.playing()
            || !host.setting_bool("zoom_wheel").unwrap_or(true)
            || !state.zoom.active(
                host.setting_bool("zoom_toggle").unwrap_or(false),
                host.is_down(ID, "zoom"),
            )
        {
            return Flow::Continue;
        }
        state.zoom.scroll(
            event.accumulated[1],
            host.setting_f64("zoom_factor").unwrap_or(4.).clamp(2., 10.) as f32,
        );
        Flow::Cancel
    }

    fn register_client_commands(
        &self,
        _: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        for usage in [
            "helium_waypoint set [name:word]",
            "helium_waypoint clear [name:word]",
            "helium_waypoint list",
            "helium_timer start",
            "helium_timer pause",
            "helium_timer reset",
            "helium_party <link:word>",
            "helium_chat",
            "helium_ping [label:text]",
            "helium_unping",
            "helium_location",
            "helium_quickplay",
            "helium_outline <species:word> <color:word>",
            "helium_keys",
            "helium_quick <slot:integer> [message:text]",
            "helium_trigger <slot:integer> <action:text>",
            "helium_lock <slot:word>",
        ] {
            event.commands.push(Command::new(usage));
        }
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let mut state = self.0.lock().unwrap();
        match event.command {
            "helium_waypoint list" => {
                let summary = state.markers.summary(host);
                if summary.is_empty() {
                    notice(host, "helium_companion.marker_none");
                } else {
                    let _ = host.chat_line(Text::literal(summary));
                }
            }
            cmd if cmd.starts_with("helium_waypoint ") => {
                let mut words = cmd.split_whitespace().skip(1);
                let action = words.next().unwrap_or("");
                let name = words.next().unwrap_or("Home");
                let msg = if words.next().is_some() {
                    "helium_companion.marker_usage"
                } else {
                    state.markers.edit(host, action, name)
                };
                notice(host, msg);
            }
            "helium_timer start" => {
                state.started.get_or_insert_with(|| host.millis());
            }
            "helium_timer pause" => {
                if let Some(at) = state.started.take() {
                    state.elapsed += host.millis().saturating_sub(at);
                }
            }
            cmd if cmd == "helium_quick" || cmd.starts_with("helium_quick ") => {
                let result = state
                    .quick_text
                    .edit(host, cmd.strip_prefix("helium_quick").unwrap_or("").trim());
                notice(host, result.err().unwrap_or("helium_companion.quick_saved"));
            }
            cmd if cmd == "helium_trigger" || cmd.starts_with("helium_trigger ") => {
                let result = state
                    .chat_actions
                    .edit(host, cmd.trim_start_matches("helium_trigger"));
                notice(
                    host,
                    result.err().unwrap_or("helium_companion.trigger_saved"),
                );
            }
            "helium_keys" => state.open_page = Some(Page::Keys),
            "helium_timer reset" => {
                state.started = None;
                state.elapsed = 0;
            }
            "helium_party off" => {
                state.link = None;
                notice(host, "helium_companion.party_left");
            }
            cmd if cmd.starts_with("helium_lock ") => {
                let line = state
                    .hotbar
                    .edit(host, cmd.trim_start_matches("helium_lock ").trim());
                let _ = host.chat_line(line);
            }
            cmd if cmd.starts_with("helium_outline ") => {
                let mut args = cmd.split_whitespace().skip(1);
                let result = match (args.next(), args.next(), args.next()) {
                    (Some(kind), Some(color), None) => state.species.edit(host, kind, color),
                    _ => Err("helium_companion.outline_usage"),
                };
                notice(
                    host,
                    result.err().unwrap_or("helium_companion.outline_saved"),
                );
            }
            "helium_quickplay" => {
                if quickplay::on_hypixel(host) {
                    state.open_page = Some(Page::Quickplay);
                } else {
                    notice(host, "helium_companion.only_hypixel");
                }
            }
            "helium_location" => {
                if let Err(key) = state.location.request(host) {
                    notice(host, key);
                }
            }
            cmd if cmd == "helium_ping"
                || cmd.starts_with("helium_ping ")
                || cmd == "helium_unping" =>
            {
                let label = match cmd {
                    "helium_unping" => None,
                    "helium_ping" => Some("Ping"),
                    _ => cmd.strip_prefix("helium_ping "),
                };
                let result = state
                    .link
                    .as_mut()
                    .ok_or("helium_companion.party_enable")
                    .and_then(|link| link.share(host, label));
                notice(host, result.err().unwrap_or("helium_companion.ping_sent"));
            }
            "helium_chat" => {
                if state.link.is_some() {
                    state.screen = None;
                    state.open_page = Some(Page::Party);
                } else {
                    notice(host, "helium_companion.party_enable");
                }
            }
            cmd if cmd.starts_with("helium_party ") => {
                // A mistyped code keeps the party already joined.
                let link = Link::attach(host, cmd.trim_start_matches("helium_party ").trim());
                let linked = link.is_some();
                if linked {
                    state.link = link;
                }
                notice(
                    host,
                    if linked {
                        "helium_companion.party_linked"
                    } else {
                        "helium_companion.party_enable"
                    },
                );
            }
            _ => return Flow::Continue,
        }
        Flow::Cancel
    }

    fn key_mapping_pre(
        &self,
        host: &mut dyn ClientHost,
        event: &mut KeyMappingPreEvent<'_>,
    ) -> Flow {
        if event.pressed && event.mapping == "key.drop" {
            self.0.lock().unwrap().hotbar.drop_key(host)
        } else {
            Flow::Continue
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let mut state = self.0.lock().unwrap();
        let pressed = host.consume_click(ID, "zoom");
        if host.playing() {
            state.zoom.tick(
                host.setting_bool("zoom_toggle").unwrap_or(false),
                pressed,
                host.is_down(ID, "zoom"),
            );
        } else {
            state.zoom = zoom::Session::default();
        }
        // Party, voice and readouts carry on behind the inventory, chat and pause screens.
        if host.local_player().is_none() && host.mod_screen() != Some(ID) {
            return;
        }
        if host.playing() {
            state.quick_text.tick(host);
            if host.consume_click(ID, "ping_party") {
                let result = state
                    .link
                    .as_mut()
                    .ok_or("helium_companion.party_enable")
                    .and_then(|link| link.share(host, Some("Ping")));
                notice(host, result.err().unwrap_or("helium_companion.ping_sent"));
            }
            if host.consume_click(ID, "quickplay") {
                if quickplay::on_hypixel(host) {
                    state.open_page = Some(Page::Quickplay);
                } else {
                    notice(host, "helium_companion.only_hypixel");
                }
            }
            if host.consume_click(ID, "hypixel_location")
                && let Err(key) = state.location.request(host)
            {
                notice(host, key);
            }
        }
        state.target_outline = if host.playing() && state.enabled.contains("target_outline") {
            match host.crosshair_target() {
                Some(CrosshairTarget::Entity { entity, .. }) => Some(entity.id()),
                _ => None,
            }
        } else {
            None
        };
        let riding = state.enabled.contains("ride_view");
        state.camera.update(host, riding);
        if host.consume_click(ID, "timer") {
            let now = host.millis();
            if let Some(at) = state.started.take() {
                state.elapsed += now.saturating_sub(at);
            } else {
                state.started = Some(now);
            }
        }
        if host.consume_click(ID, "party") && state.link.is_some() {
            state.open_page = Some(Page::Party);
        }
        if host.consume_click(ID, "keys") {
            state.open_page = Some(Page::Keys);
        }
        // A page asked for in chat waits until the chat screen has closed.
        if (host.playing() || host.mod_screen() == Some(ID))
            && let Some(page) = state.open_page.take()
        {
            state.page = page;
            state.screen = None;
            drop(state);
            host.mod_screen_open(ID);
            state = self.0.lock().unwrap();
        }
        if let Some(action) = state.action.take() {
            let result = match action {
                screens::Action::Message(message) => state
                    .link
                    .as_mut()
                    .ok_or("helium_companion.party_enable")
                    .and_then(|link| link.send(host, &message)),
                screens::Action::Join(queue) => quickplay::join(host, queue),
            };
            match result {
                Ok(()) => {
                    state.screen = None;
                    drop(state);
                    host.mod_screen_close(ID);
                    state = self.0.lock().unwrap();
                }
                Err(key) => notice(host, key),
            }
        }
        let now = host.millis();
        if now.saturating_sub(state.last_poll) < 200 {
            return;
        }
        state.last_poll = now;
        if state.enabled.contains("tiers") {
            state.tiers.poll(host, now);
        }
        if let Some(link) = &mut state.link
            && !link.poll(host)
        {
            state.link = None;
            notice(host, "helium_companion.party_left");
        }
        state.update_hud(host, now);
    }

    fn screen_init_post(&self, _: &dyn ClientHost, _: &mut ScreenInitPostEvent<'_>) {
        self.0.lock().unwrap().zoom = zoom::Session::default();
    }

    fn client_level_unload(&self, host: &mut dyn ClientHost, _: &mut ClientLevelUnloadEvent<'_>) {
        let mut state = self.0.lock().unwrap();
        state.camera.reset(host);
        state.zoom = zoom::Session::default();
        state.open_page = None;
        state.markers = Markers::default();
        state.location = location::Location::default();
        state.item_tracker = item_tracker::ItemTracker::default();
        if let Some(link) = &mut state.link {
            link.clear_markers();
        }
        state.target_outline = None;
        state.labels.clear();
        state.screen = None;
        state.action = None;
    }

    // Kept across dimension changes; a new connection starts again.
    fn client_player_logging_out(
        &self,
        _: &mut dyn ClientHost,
        _: &mut ClientPlayerLoggingOutEvent,
    ) {
        self.0.lock().unwrap().combat_stats = kill_sound::CombatStats::default();
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        if event.gui_hidden || !host.playing() {
            return;
        }
        let state = self.0.lock().unwrap();
        let [width, height] = event.batch.size();
        if state.enabled.contains("attack_charge")
            && let Some(charge) = host.local_attack_strength_scale(0.0)
            && (0.0..1.0).contains(&charge)
        {
            let label = format!("{:.0}%", charge * 100.);
            let x = (width - event.batch.text_width(&label)) * 0.5;
            event
                .batch
                .text(&label, [x, height * 0.5 + 18.0], 0xffede8ff, true);
        }
        if state.enabled.contains("player_model")
            && let Some(player) = host.local_player()
        {
            let rect = [5., height * 0.5 - 30., 43., height * 0.5 + 30.];
            let view = GuiEntityView::new(
                rect,
                25.,
                0.,
                GuiEntityLook::Turned {
                    yaw: 12.,
                    pitch: 0.,
                },
            );
            let _ = event
                .batch
                .entity(&GuiEntity::existing(player.entity()), view);
        }
        let top = state
            .map
            .filter(|m| m.corner == Corner::TopRight)
            .map_or(8., |m| m.size + 12.);
        for (i, text) in state.labels.iter().enumerate() {
            let x = (width - event.batch.text_width(text) - 6.).max(2.);
            event
                .batch
                .text(text, [x, top + i as f32 * 10.], 0xffede8ff, true);
        }
        // Read here, every frame, so the tenths run smoothly.
        if state.started.is_some() || state.elapsed > 0 {
            let now = host.millis();
            let ms = state.elapsed + state.started.map_or(0, |at| now.saturating_sub(at));
            let text = format!(
                "{:02}:{:02}.{:01}",
                ms / 60000,
                ms / 1000 % 60,
                ms / 100 % 10
            );
            let x = (width - event.batch.text_width(&text) - 6.).max(2.);
            let y = top + state.labels.len() as f32 * 10.;
            event.batch.text(&text, [x, y], 0xffede8ff, true);
        }
    }

    fn render_level_stage(&self, _: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        if event.stage == RenderLevelStage::AfterLevel {
            let state = self.0.lock().unwrap();
            state.markers.draw(event.draw);
            if state.enabled.contains("party_pings")
                && let Some(link) = &state.link
            {
                link.draw_markers(event.draw);
            }
            if let Some(([x, y, z], r)) = state.height_grid {
                let (x, y, z, r) = (f64::from(x), f64::from(y), f64::from(z), f64::from(r));
                let mut lines = Vec::with_capacity((r as usize + 1) * 4);
                for i in 0..=2 * r as i32 + 1 {
                    let offset = f64::from(i) - r;
                    for (a, b) in [
                        ([x + offset, y, z - r], [x + offset, y, z + r + 1.]),
                        ([x - r, y, z + offset], [x + r + 1., y, z + offset]),
                    ] {
                        lines.push(WorldLine::new(a, b, 0xc0ffb347, 1., WorldDepth::Tested));
                    }
                }
                let _ = event.draw.lines(&lines);
            }
        }
    }

    fn client_chat_received(
        &self,
        host: &mut dyn ClientHost,
        event: &mut ClientChatReceivedEvent<'_>,
    ) -> Flow {
        if !event.overlay
            && host.setting_bool("chat_actions").unwrap_or(false)
            && let Ok(message) = host.text_string(event.message)
        {
            let now = host.millis();
            let mut state = self.0.lock().unwrap();
            let actions = state.chat_actions.received(host, &message, now);
            for action in &actions {
                match action {
                    chat_actions::Action::Start => {
                        state.started.get_or_insert(now);
                    }
                    chat_actions::Action::Pause => {
                        if let Some(at) = state.started.take() {
                            state.elapsed += now.saturating_sub(at);
                        }
                    }
                    chat_actions::Action::Bell => {}
                }
            }
            drop(state);
            if actions.contains(&chat_actions::Action::Bell) {
                let _ = host.play_local_sound(
                    &mod_api::SoundPlay::ui("minecraft:block.note_block.bell"),
                    0,
                );
            }
        }
        if event.system && !event.overlay {
            let sound = host.setting_bool("kill_sound").unwrap_or(false);
            if (sound || host.setting_bool("combat_stats").unwrap_or(false))
                && let Some(player) = host.local_player()
            {
                let credited = self
                    .0
                    .lock()
                    .unwrap()
                    .combat_stats
                    .record(event.message, player.uuid());
                if credited && sound {
                    kill_sound::play(host);
                }
            }

            let mut state = self.0.lock().unwrap();
            if state.location.waiting(host.millis())
                && let Ok(line) = host.text_string(event.message)
            {
                state.location.accept(&line);
            }
        }
        Flow::Continue
    }

    fn render_tooltip_gather_components(
        &self,
        host: &dyn ClientHost,
        event: &mut RenderTooltipGatherComponentsEvent<'_>,
    ) -> Flow {
        let state = self.0.lock().unwrap();
        items::tooltip(
            host,
            event,
            state.enabled.contains("container_preview"),
            state.enabled.contains("item_details"),
        );
        Flow::Continue
    }

    fn render_hand(&self, _: &dyn ClientHost, event: &mut RenderHandEvent<'_, '_>) -> Flow {
        let preset = self.0.lock().unwrap().hand_animation;
        let hand = &mut event.render;
        let arc = (std::f32::consts::PI * hand.swing.clamp(0., 1.)).sin();
        match preset {
            1 => {
                hand.translation[2] += 0.10 * arc;
                hand.rotation[0] += 12. * arc;
            }
            2 => {
                let side = if hand.hand == Hand::Main { 1. } else { -1. };
                hand.rotation[2] += 24. * arc * side;
                hand.translation[1] += 0.05 * arc;
            }
            3 => {
                hand.translation[1] -= 0.12;
                hand.rotation[0] -= 5. * arc;
            }
            _ => (),
        }
        Flow::Continue
    }

    fn entity_outline(&self, _: &dyn ClientHost, event: &mut EntityOutlineEvent<'_>) {
        let state = self.0.lock().unwrap();
        if state.target_outline == Some(event.entity_id)
            && event.kind != "minecraft:player"
            && event.outline.is_none()
        {
            *event.outline = state.species.color(event.kind, state.outline_color);
        }
    }

    fn play_sound(&self, _: &dyn LoopContext, event: &mut PlaySoundEvent<'_>) {
        let Some(sound) = event.sound.as_mut() else {
            return;
        };
        let state = self.0.lock().unwrap();
        let id = sound
            .identifier
            .strip_prefix("minecraft:")
            .unwrap_or(&sound.identifier);
        let soften = (state.enabled.contains("reduce_loud")
            && matches!(
                id,
                "entity.lightning_bolt.thunder" | "entity.generic.explode"
            ))
            || (state.enabled.contains("quiet_weather")
                && matches!(sound.source, SoundSource::Weather))
            || (state.enabled.contains("quiet_portals") && id.starts_with("block.portal."))
            || (state.enabled.contains("quiet_caves") && id == "ambient.cave");
        if soften {
            sound.volume *= 0.25;
        }
    }

    fn toast_add(&self, _: &dyn ClientHost, event: &mut ToastAddEvent<'_>) -> Flow {
        let state = self.0.lock().unwrap();
        if (event.kind == ToastKind::Recipe && state.enabled.contains("quiet_recipes"))
            || (event.kind == ToastKind::Tutorial && state.enabled.contains("quiet_tutorials"))
        {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn tab_list_latency_width(&self, _: &dyn ClientHost, event: &mut TabListLatencyWidthEvent) {
        let state = self.0.lock().unwrap();
        if state.enabled.contains("ping") {
            event.width = event.width.max(44);
        }
        if state.enabled.contains("tiers") {
            event.width = event.width.saturating_add(29);
        }
    }

    fn tab_list_latency_draw(
        &self,
        _: &dyn ClientHost,
        event: &mut TabListLatencyDrawEvent<'_>,
    ) -> Flow {
        let mut state = self.0.lock().unwrap();
        let [mut left, top, right, _] = event.bounds;
        if state.enabled.contains("tiers") && right - left >= 39 {
            let now = state.last_poll;
            if let Some(label) = state.tiers.label(event.player_uuid, now) {
                event
                    .draw
                    .text(label, [left as f32 + 1., top as f32], 0xffcbbaff, false);
            }
            left += 29;
        }
        if !state.enabled.contains("ping") || event.latency_ms < 0 {
            return Flow::Continue;
        }
        if right - left < 18 {
            return Flow::Continue;
        }
        let color = match event.latency_ms {
            0..=99 => 0xffa1e8a4,
            100..=249 => 0xffffd477,
            _ => 0xffff8e92,
        };
        event.draw.text(
            &format!("{} ms", event.latency_ms),
            [left as f32 + 1., top as f32],
            color,
            false,
        );
        Flow::Cancel
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if host.mod_screen() != Some(ID) {
            return;
        }
        let [w, h] = event.draw.size();
        let mut state = self.0.lock().unwrap();
        let page = state.page;
        // A resized window lays the panel out again, keeping what was typed.
        let typed = if state.screen_size != [w, h] {
            state.screen.take().and_then(|screen| screen.typed())
        } else {
            None
        };
        state.screen_size = [w, h];
        let screen = state
            .screen
            .get_or_insert_with(|| CompanionScreen::new(page, host, w, h));
        if let Some(typed) = typed {
            screen.set_typed(&typed);
        }
        screen.draw(host, event.draw, event.screen.mouse);
    }
    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        self.input(host, |w| {
            w.mouse_pressed(host, event.screen.mouse, event.button, event.modifiers)
        })
    }
    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        if host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        let mut state = self.0.lock().unwrap();
        let taken = state
            .screen
            .as_mut()
            .is_some_and(|screen| screen.scroll(event.scroll[1] as f32));
        if taken { Flow::Cancel } else { Flow::Continue }
    }
    fn screen_mouse_button_released_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> Flow {
        self.input(host, |w| w.mouse_released(event.button))
    }
    fn screen_mouse_dragged_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseDraggedPreEvent<'_>,
    ) -> Flow {
        self.input(host, |w| {
            w.mouse_dragged(host, event.screen.mouse, event.button)
        })
    }
    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        self.input(host, |w| w.key_pressed(host, event.key, event.modifiers))
    }
    fn screen_char_typed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenCharTypedPreEvent<'_>,
    ) -> Flow {
        self.input(host, |w| w.char_typed(host, event.c))
    }
}
