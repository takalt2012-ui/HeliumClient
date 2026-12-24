# Code review notes

The code (about 2.5 million lines) is reviewed one small piece at a time. Each round: read one piece,
write the findings here, stop. Nothing here has been compiled or run unless it says so.

## Open

- A recording started mid-session leaves out entities' status effects and attributes (size, max
  health and so on): `studio/entity_mirror.rs` does not keep them.
- Replay looping is never switched on; if it is, it would restart without rebuilding the world
  (`studio/replay.rs`, `advance`).
- Rewinding a replay still rebuilds from the start, so it takes as long as before; it no longer
  blocks the window while applying packets. Needs testing in the app. Snapshots during playback
  would make it faster.

## Fixed

- Piece 2: Play did nothing once a replay had reached its end.
- Recording stopped for good if the writer fell 2048 packets behind.
- Free camera: the wheel did not change speed; locking to an empty path froze the camera;
  Shift did not go down and left Ctrl did not boost.
- Dragging a camera keyframe could switch to another with the same time.
- The selected keyframe was not highlighted on the camera path.
- Piece 1: the camera path mirrored the yaw between keyframes (`studio/spline.rs`, `quat_to_euler`).

## Pieces

Done:

1. Replay studio: `studio/spline.rs`, `camera.rs`, `configuration.rs`. Fixed the yaw bug and a
   comment that called the spline "centripetal".
2. Replay studio: `studio/replay.rs`, `recorder.rs`, `snapshot.rs`, `entity_mirror.rs`

Next, in order:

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
