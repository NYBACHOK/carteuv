# AGENTS.md

Guidance for coding agents working on CarteUV. Read this before changing code.

## Project

CarteUV is a small MAVLink ground-control station with a QGroundControl-like
feature set: UDP connection/autodetection, an OpenStreetMap/satellite map,
vehicle and GPS trails, a MAVLink inspector, `STATUSTEXT`, parameters and
MAVLink forwarding.

This is a personal, AI-generated project tuned to one user's tastes. It is not
a general-purpose QGC replacement and must be reviewed/tested before any
real-world use.

## Ground rules

- Keep all I/O and runtime work out of `carteuv-core`. The core is a pure Crux
  application: model, events, effects, projection and view models.
- `carteuv-common` is the Rust shell for Crux. MAVLink, UDP scanning, tile
  downloads, sled cache access and forwarding belong here.
- `carteuv-ui` only dispatches core events and renders `ViewModel`.
- Do not add tests unless the user asks. A dev simulator exists instead.
- Run `cargo fmt` and `cargo clippy` after changes. The workspace warns on
  `clippy::pedantic`; keep the output clean and let CI promote warnings with
  `-D warnings` if desired.
- Commits are allowed; do not push.
- Write code in the style of the existing crates. Prefer explicit types and
  small modules over clever abstractions.

## Environment

Development and verification use the `ubuntu26` distrobox:

```bash
distrobox enter ubuntu26 -- zsh -ic '<command>'
```

Use `zsh -ic` (interactive zsh). The bash login environment does not have the
Rust environment configured.

The development container has the native libraries needed for X11/Wayland,
OpenSSL, Vulkan/lavapipe, Xvfb and (after setup) WebKitGTK for the webview
feature.

## Layout

| Path | Purpose |
| --- | --- |
| `carteuv-core/src/app.rs` | Crux `App` update/view implementation |
| `carteuv-core/src/model.rs` | model and view-model types |
| `carteuv-core/src/events.rs` | core events (UI, link, telemetry, tiles) |
| `carteuv-core/src/effects.rs` | shell effects/operations |
| `carteuv-core/src/geo.rs` | Web-Mercator projection, tile layout, trails |
| `carteuv-common/src/shell.rs` | Tokio runtime, Crux effect runner, UI subscription |
| `carteuv-common/src/link.rs` | MAVLink transport, decode, stats, fan-out |
| `carteuv-common/src/messages.rs` | inspector field extraction from generated message data |
| `carteuv-common/src/mission.rs` | mission download request/response helpers |
| `carteuv-common/src/params.rs` | parameter decoding, grouping and PARAM_REQUEST_LIST construction |
| `carteuv-common/src/scan.rs` | UDP MAVLink port autodetection |
| `carteuv-common/src/tiles.rs` | tile network fetch + persistent sled cache |
| `carteuv-common/src/video.rs` | GStreamer RTSP/UDP H.264/H.265 video feeds |
| `carteuv-common/src/video_history.rs` | five recent stream URLs per camera in sled |
| `carteuv-common/examples/sim.rs` | local MAVLink simulator |
| `carteuv-ui/assets/style.css` | application stylesheet (`include_str!` from `style.rs`) |
| `carteuv-ui/assets/icon.svg` | brand icon, also mirrored by the generated native window icon |
| `carteuv-ui/src/viewport.rs` | native window-size hook and `MapResize` reporting |
| `carteuv-ui/src/video_panel.rs` | video pane, camera tabs, source editor and history |
| `scripts/package-linux.sh` | local `.deb` / `.rpm` packaging |
| `carteuv-ui/Cargo.toml` | cargo-packager metadata for macOS DMG and Windows NSIS |

## Build and verify

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo build -p carteuv-ui --bin carteuv
cargo check -p carteuv-ui --no-default-features --features webview
```

`cargo run` defaults to the UI crate via `default-members`.

## Runtime smoke test

Start the simulator first, then the app, under Xvfb:

```bash
unset WAYLAND_DISPLAY
export WINIT_UNIX_BACKEND=x11 WGPU_BACKEND=vulkan LIBGL_ALWAYS_SOFTWARE=1
export RUST_LOG=carteuv=debug,warn

xvfb-run -a -s "-screen 0 1440x900x24 +extension GLX +render -noreset" zsh -c '
  env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE target/debug/examples/sim &
  sleep 1
  env -u WAYLAND_DISPLAY -u XDG_SESSION_TYPE target/debug/carteuv &
  sleep 12
  import -window $(xdotool search --name CarteUV | head -1) /tmp/carteuv.png
'
```

Notes:

- The Dioxus Native 0.8 Vello GPU renderer works with the Vulkan backend under
  Xvfb/lavapipe. The GL backend may fail to create an adapter.
- Unset `WAYLAND_DISPLAY`; otherwise EGL may try an inaccessible host Wayland
  socket.
- Winit warnings about XSETTINGS, clipboard selection owners and DRI3 are
  normal in headless Xvfb.
- Keyboard input in the headless test needs `xdotool windowfocus --sync <wid>`
  before typing.

Useful simulator commands:

```bash
cargo run -p carteuv-common --example sim
cargo run
```

The simulator publishes on `udpout:127.0.0.1:14550`; the app auto-scans and
connects. Set `CARTEUV_SIM_PORT` to use another local UDP port. Set
`CARTEUV_CONNECTION=udpin:0.0.0.0:<port>` to start with an explicit connection
and skip scanning; `CARTEUV_NO_AUTOSCAN=1` only skips the scan.

## Important implementation details

### Dioxus versions

`dioxus` and `dioxus-native` are pinned to `=0.8.0-alpha.4`. The alpha is used
because native `use_window`/`use_window_event` give the UI the real window size
for an undistorted map. Do not bump these casually; the map resize logic and
window attributes API may change.

The default feature is `native`. The `webview` feature compiles the same
components with `dioxus/desktop`; enabling both is a compile error, so select
it with `--no-default-features --features webview`. Keep renderer-specific code
behind `#[cfg]` and keep `carteuv-ui/src/viewport.rs` as the only window-size
abstraction.

The workspace MSRV is Rust 1.92 (required by the GStreamer bindings).

### Map and tiles

- The map is a single inline SVG. The view box is the actual map area size,
  reported by `UiEvent::MapResize`.
- Tiles are downloaded in `carteuv-common`, not by the renderer. They are
  converted to data URLs and sent to the core as `TileData`.
- The persistent cache uses sled. Keys are:
  `tile/{osm|sat}/{zoom:02}/{x:07}/{y:07}`.
  This allows prefix scans such as `tile/osm/16/` for a source/zoom zone.
- Cache location: `dirs::cache_dir()/carteuv/tiles` (Linux:
  `~/.cache/carteuv/tiles`). Override with `CARTEUV_TILE_CACHE`.
- The cache stores raw image bytes; MIME is detected from magic bytes. It is
  intentionally unbounded on disk and safe to delete.
- Do not add a SQL dependency unless tile metadata/history actually needs
  querying. Sled is an older beta engine, but the cache is disposable.
- OSM and Esri World Imagery are public raster services. Keep concurrency
  bounded and respect provider policies.

### MAVLink

- The enabled dialect is `ardupilotmega` (which includes common messages).
- `MavHeader.system_id` is `u32`, `component_id` is `u8` in mavlink 0.21.
- Auto-scan binds candidate UDP ports in parallel and looks for a MAVLink
  frame; it then reconnects the real `udpin` socket.
- The app sends a GCS heartbeat. A connection is confirmed as connected only
  on the first autopilot heartbeat; if none arrives for 10 seconds the shell
  watches for silence and emits `LinkEvent::Disconnected`.
- Parameters are requested with `PARAM_REQUEST_LIST` after the first heartbeat
  identifies the target system/component. The arm/disarm button sends
  `MAV_CMD_COMPONENT_ARM_DISARM` via `COMMAND_LONG`; the mode selector sends
  `MAV_CMD_DO_SET_MODE` for ArduPilot vehicles only (custom mode ids differ
  between autopilots). UI state is updated from the next heartbeat, not
  optimistically.
- Only autopilot heartbeats update the vehicle/mode state and target ids;
  gimbal/camera/GCS heartbeats are still visible in the inspector but do not
  replace the vehicle or redirect commands.
- `BATTERY_STATUS` updates are kept per battery id; batteries with no valid
  cell voltages are removed. Batteries are cleared on disconnect.
- Inspector fields are extracted from serde message data into name/value rows;
  text fields such as `STATUSTEXT.text` stay text.
- Parameters are grouped by the first segment before `_`, stripping trailing
  digits (`BATT4_MONITOR` -> `BATT`). Groups with 10 or more parameters start
  collapsed; the fold state is kept in core UI state.
- Mission items are downloaded after the first autopilot heartbeat with
  `MISSION_REQUEST_LIST` / `MISSION_REQUEST_INT`, kept sorted by sequence and
  drawn as numbered waypoints plus a separate line layer. Mission editing is
  not supported.
- Video feeds are configured in the UI. Each camera tab (`CAM1`, `CAM2`) has a
  URL (`rtsp://` or `udp://host:port`) and an H.264/H.265 codec choice, both
  defaulting to local RTSP. No GStreamer pipeline is opened at startup or just
  by selecting a tab: the Start button sends a `VideoOperation` effect, and Stop
  sends `VideoStopOperation`. The shell replaces that channel's pipeline,
  re-encodes frames as JPEG data URLs and sends `VideoFrame` events. Running
  cameras are stacked vertically in the video pane; the main view shows the
  video or map full-height, or the map on top and video below in split mode
  (`MainPane`/`MainViewModel`). Tapping the other tab opens split mode; tapping
  the active tab collapses or closes it (`MainPane::Closed` /
  `RightView::Closed`). The shell keeps the five most recent URLs per camera in
  sled (`CARTEUV_VIDEO_HISTORY`, default `~/.cache/carteuv/video-history`) and
  reports them back as `Event::VideoHistory`. There is no audio path and no
  bundled GStreamer runtime.
- Forwarding re-encodes decoded messages with the original header to each
  `udpout:` target. Unknown message IDs are not forwarded.
- Map trails: vehicle from `GLOBAL_POSITION_INT`, GPS1 from `GPS_RAW_INT`,
  GPS2 from `GPS2_RAW`. Invalid/zero fix values are ignored.

### CSS

Edit `carteuv-ui/assets/style.css`, not an inline string. `style.rs` exposes it
via `include_str!("../assets/style.css")`.

## Gotchas

- `carteuv-core::ViewModel` intentionally implements `PartialEq` as always
  false so Dioxus rerenders each new shell snapshot.
- The shell owns its own Tokio runtime; UI futures only await watch-channel
  changes.
- Avoid adding I/O or network calls to the core; add an effect instead.
- The `webview` build needs WebKitGTK/JavaScriptCore development packages.
- Keep the README honest about the project's personal, AI-generated nature.
