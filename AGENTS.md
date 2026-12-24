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
- If a request is ambiguous, ask a clarifying question instead of guessing what
  the user meant.
- Code review workflow: on a feature branch run
  `ocr review --from master -o Review.json -f json`. When already on `master`,
  there is no diff base, so run `ocr scan -o Review.json -f json` instead.
  Resolve the findings, then remove `Review.json`.
- `carteuv-common-*` crates contain the Rust shell for Crux. Link, scan, tile,
  storage, video and runtime work stay in their respective crates.
- `carteuv-ui-*` crates render the UI. `carteuv-ui` is only the application root
  that composes the map, panels, video and icons; the feature crates only
  dispatch core events and render `ViewModel`.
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
| `carteuv-common/carteuv-common-shell/src/shell.rs` | Tokio runtime, Crux effect runner, UI subscription |
| `carteuv-common/carteuv-common-link/src/link.rs` | MAVLink transport, decode, stats, fan-out |
| `carteuv-common/carteuv-common-link/src/messages.rs` | inspector field extraction from generated message data |
| `carteuv-common/carteuv-common-link/src/mission.rs` | mission download request/response helpers |
| `carteuv-common/carteuv-common-link/src/params.rs` | parameter decoding, grouping and PARAM_REQUEST_LIST construction |
| `carteuv-common/carteuv-common-scan/src/lib.rs` | UDP MAVLink port autodetection |
| `carteuv-common/carteuv-common-tiles/src/lib.rs` | tile network fetch |
| `carteuv-common/carteuv-common-storage/src/tile_store.rs` | persistent fjall tile cache |
| `carteuv-common/carteuv-common-storage/src/forward_history.rs` | ten recent forwarding targets in fjall |
| `carteuv-common/carteuv-common-storage/src/options.rs` | persistent application options (font size) |
| `carteuv-common/carteuv-common-video/src/lib.rs` | GStreamer RTSP/UDP H.264/H.265 video feeds |
| `carteuv-common/carteuv-common-storage/src/video_history.rs` | five recent stream URLs per camera in fjall |
| `carteuv-common/carteuv-common-link/examples/sim.rs` | local MAVLink and video simulator |
| `carteuv-ui/src/app.rs` | application root and component composition |
| `carteuv-ui/carteuv-ui-map/src/lib.rs` | map panel, trails and mission rendering |
| `carteuv-ui/carteuv-ui-map/src/viewport.rs` | native window-size hook and `MapResize` reporting |
| `carteuv-ui/carteuv-ui-panels/src/lib.rs` | inspector, messages and parameters panes |
| `carteuv-ui/carteuv-ui-video/src/lib.rs` | video pane, camera tabs, source editor and history |
| `carteuv-ui/carteuv-ui-icons/src/icons/*.rs` | one SVG icon per file, included with `include!` |
| `carteuv-ui/assets/style.css` | application stylesheet (`include_str!` from `style.rs`) |
| `carteuv-ui/assets/icon.svg` | brand icon, also mirrored by the generated native window icon |
| `scripts/package-linux.sh` | local `.deb` / `.rpm` packaging |
| `scripts/package-windows.ps1` | native/webview Windows installer build |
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
cargo run -p carteuv-common-link --example sim
cargo run
```

The simulator publishes on `udpout:127.0.0.1:14550`; the app auto-scans and
connects. Set `CARTEUV_SIM_PORT` to use another local UDP port. Set
`CARTEUV_CONNECTION=udpin:0.0.0.0:<port>` to start with an explicit connection
and skip scanning; `CARTEUV_NO_AUTOSCAN=1` only skips the scan. Run only one
simulator per port: the second instance is rejected, because duplicate streams
interleave positions and make the vehicle marker and trails jump.

## Important implementation details

### Dioxus versions

`dioxus` and `dioxus-native` are pinned to `=0.8.0-alpha.4`. The alpha is used
because native `use_window`/`use_window_event` give the UI the real window size
for an undistorted map. Do not bump these casually; the map resize logic and
window attributes API may change.

The default feature is `native`. The `webview` feature compiles the same
components with `dioxus/desktop`; enabling both is a compile error, so select
it with `--no-default-features --features webview`. Keep renderer-specific code
behind `#[cfg]` and keep `carteuv-ui/carteuv-ui-map/src/viewport.rs` as the only
window-size abstraction. The webview variant hides the OS window menu bar.

The workspace MSRV is Rust 1.92 (required by the GStreamer bindings).

### Map and tiles

- The map is a single inline SVG. The view box is the actual map area size,
  reported by `UiEvent::MapResize`.
- Tiles are downloaded in `carteuv-common-tiles`, not by the renderer. They are
  converted to data URLs and sent to the core as `TileData`.
- The persistent cache uses fjall. Keys are:
  `tile/{osm|sat}/{zoom:03}/{x:010}/{y:010}`.
  This allows prefix scans such as `tile/osm/016/` for a source/zoom zone.
- Cache location: `dirs::cache_dir()/carteuv/tiles` (Linux:
  `~/.cache/carteuv/tiles`). Override with `CARTEUV_TILE_CACHE`.
- The cache stores raw image bytes; MIME is detected from magic bytes. It is
  intentionally unbounded on disk and safe to delete.
- Do not add a SQL dependency unless tile metadata/history actually needs
  querying. Fjall is a pure-Rust LSM engine; the cache is disposable.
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
- Arm/disarm (`MAV_CMD_COMPONENT_ARM_DISARM`) and mode changes
  (`MAV_CMD_DO_SET_MODE`) show a pending command chip and update it from
  `COMMAND_ACK` (accepted, temporarily rejected, denied, unsupported, failed,
  in progress, cancelled, not in control). If no acknowledgement arrives within
  three seconds the chip shows `timed out`. Vehicle state still comes from the
  next heartbeat.
- Only autopilot heartbeats update the vehicle/mode state and target ids;
  gimbal/camera/GCS heartbeats are still visible in the inspector but do not
  replace the vehicle or redirect commands. For each connection the link
  latches the first autopilot `(system, component)` pair (preferring component
  1 if it appears after another autopilot-like component); other heartbeats do
  not retarget the vehicle or clear/re-request parameters. The target is
  re-latched if the accepted autopilot stops heartbeating for 3 seconds.
- `BATTERY_STATUS` updates are kept per battery id; batteries with no valid
  cell voltages are removed. Batteries are cleared on disconnect.
- Inspector fields are extracted from serde message data into name/value rows;
  text fields such as `STATUSTEXT.text` stay text.
- Parameters are grouped by the first segment before `_`, stripping trailing
  digits (`BATT4_MONITOR` -> `BATT`). Groups with 10 or more parameters start
  collapsed; the fold state is kept in core UI state. The filter is a
  case-insensitive substring match; `&` separates multiple prefix terms, so
  `NAV&GAS` shows parameters starting with `NAV` or `GAS`.
- Parameter writes send `PARAM_SET` with the original parameter type. The UI is
  not updated optimistically: a write stays pending until a matching
  `PARAM_VALUE` arrives, and becomes failed if no matching value arrives within
  three seconds. The confirmed/failed marker is cleared two seconds later.
- Pressing Request clears the currently loaded parameter list before asking for
  a fresh one.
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
  fjall (`CARTEUV_VIDEO_HISTORY`, default `~/.cache/carteuv/video-history`) and
  reports them back as `Event::VideoHistory`. There is no audio path and no
  bundled GStreamer runtime.
- Forwarding re-encodes decoded messages with the original header to each
  `udpout:` target. Unknown message IDs are not forwarded. The shell keeps the
  last ten forwarding targets in fjall (`CARTEUV_FORWARD_HISTORY`, default
  `~/.cache/carteuv/forward-history`) and reports them as
  `Event::ForwardHistory`; selecting a history entry adds it as a target.
- Application options live in fjall (`CARTEUV_SETTINGS`, default
  `~/.config/carteuv/settings`). The Options menu currently exposes only a
  persisted 10–22px font-size slider. Font scaling uses `--font-7` through
  `--font-13` and `--font-28` CSS variables set on `.app`.
- Right-panel width and the right split-pane ratio are UI-local Dioxus signals
  and are intentionally not persisted. Dragging the right panel wider shrinks
  its flex container while the map SVG keeps its logical pixel size and is
  clipped (`MapPanel` only grows the map logical viewport when room returns).
- Map wheel zoom uses inverted scroll direction: wheel down (`delta > 0`)
  zooms in and wheel up zooms out.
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
- The root `.app` must stay viewport-sized (`100vw`/`100vh`). The Dioxus root
  does not propagate a height, so percentage sizing collapses the shell to its
  content height and the layout grows as messages arrive.
- The `webview` build needs WebKitGTK/JavaScriptCore development packages.
- Keep the README honest about the project's personal, AI-generated nature.
