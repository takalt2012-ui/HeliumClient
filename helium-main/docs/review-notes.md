# Code review notes

The code (about 2.5 million lines) is reviewed one small piece at a time. Each round: read one piece,
write the findings here, stop. Nothing here has been compiled or run unless it says so.

## Open

- Rewinding a replay rebuilds it from the start and freezes (`game/runtime/replay.rs`,
  `seek_studio_replay`). Likely fix: snapshots during playback.

## Fixed

- Dragging a camera keyframe could switch to another with the same time.
- The selected keyframe was not highlighted on the camera path.
- Piece 1: the camera path mirrored the yaw between keyframes (`studio/spline.rs`, `quat_to_euler`).

## Pieces

Done:

1. Replay studio: `studio/spline.rs`, `camera.rs`, `configuration.rs`. Besides the yaw bug: the
   spline is called "centripetal" in its comment but is the uniform kind (minor).

Next, in order:

2. Replay studio: `studio/replay.rs`, `recorder.rs`, `snapshot.rs`, `entity_mirror.rs`
3. Replay studio: `studio/mcpr.rs`
4. Replay studio: `studio/timeline_ui.rs`, `topbar.rs`, `path_render.rs`
5. Replay studio glue: `game/interface/studio.rs`, `game/runtime/replay.rs`
6. Launcher downloads and updates: `launcher/src/backend.rs` (in thirds)
7. Launcher: `native_mods.rs`, `account.rs`, `cli.rs`
8. Launcher pages
9. Game client: window, input and frame loop
10. Rendering (`horizon-client-render`, many pieces)
11. Protocol and server
12. World (`horizon-world`, many pieces)
13. Mod crates and the rest
