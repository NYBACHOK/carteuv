# CarteUV

A small MAVLink ground-control station built around [Crux](https://github.com/redbadger/crux) and a native [Dioxus](https://dioxuslabs.com/) UI.

The goal is a QGroundControl-like tool with a deliberately small feature set: connect to a UDP MAVLink stream, show the vehicle on a map, inspect incoming messages, read `STATUSTEXT` messages and load and edit parameters.

## Project status

This is a personal project, made for one person's tastes and workflow. It was mainly ***generated*** with an AI coding agent and is not a general-purpose replacement for QGroundControl. Treat it as an experiment: review and test it before using it around real aircraft or on any safety-relevant task.

## Features

- UDP MAVLink connection with manual address entry (`udpin:0.0.0.0:14550`, `udpout:…`, etc.).
- UDP autodetection: the app scans the usual MAVLink ports on startup and when **Scan** is pressed, then connects to the first stream it finds.
- Web-Mercator map with two raster sources:
  - OpenStreetMap
  - Esri World Imagery satellite tiles
- Vehicle trail from `GLOBAL_POSITION_INT`, plus separate GPS1 (`GPS_RAW_INT`) and GPS2 (`GPS2_RAW`) trails.
- Mission display: mission items are fetched with `MISSION_REQUEST_LIST` / `MISSION_REQUEST_INT` and drawn as numbered waypoints with an optional line between them.
- GStreamer video below the map. Tapping **VID** from a single map view opens the map-above-video split; tapping it again collapses to video-only. Tapping the active **VID/MAP** tab closes the main view and shows the CarteUV branding screen.
- Two camera tabs (`CAM1`, `CAM2`), each with its own editable RTSP or UDP/RTP source, H.264/H.265 selector, **Start/Restart/Stop** buttons, and five recent stream URLs. Both default to local RTSP, and no pipeline starts until you press Start. If both cameras are running they are stacked vertically inside the video pane.
- Per-layer visibility toggles, follow mode, fit-to-data, pan, zoom and map-source switch. Waypoints and the mission path can be hidden independently, as can each trail.
- QGC-style MAVLink inspector:
  - every received message type, count, ID and latest fields;
  - fields are shown as plain name/value rows, with text fields rendered as text;
  - filter, pause and clear;
  - select a message type to inspect its latest decoded values.
- `STATUSTEXT` pane with severity and timestamp.
- Parameter pane with `PARAM_REQUEST_LIST`, filtering and live values. Filtering is case-insensitive; `&` separates multiple prefix terms, so `NAV&GAS` shows parameters starting with either prefix. Parameters can be edited; each write sends `PARAM_SET` and is marked confirmed only after the vehicle reports the requested value, with a pending indicator, a timeout failure state, and a marker that clears shortly afterwards. Pressing Request clears the current list before reloading it. Parameters are grouped by their first name segment (for example `BATT_CAPACITY`, `BATT_AMP_PERVLT` and `BATT4_MONITOR` all appear under `BATT`). Groups with 10 or more parameters start collapsed and can be expanded or folded from the group header. The list is requested automatically when the first vehicle heartbeat identifies the target system/component.
- Arm/disarm toggle next to the connection status. It only appears when a vehicle heartbeat is present and sends `MAV_CMD_COMPONENT_ARM_DISARM`.
- Flight-mode selector beside the arm button. It shows the current ArduPilot mode and sends `MAV_CMD_DO_SET_MODE` for the selected mode. The selector is limited to ArduPilot vehicles because custom mode ids differ between autopilots.
- Command acknowledgement chip in the top bar for arm/disarm and mode commands. It shows pending, accepted, denied/rejected/unsupported, in-progress, or timed-out status from `COMMAND_ACK`.
- Compact battery status in the top bar for each active battery (voltage and remaining percentage). Batteries with no valid cell data are ignored.
- Clear-all-trails button under the vehicle/GPS layer toggles.
- MAVLink forwarding/fan-out to any number of `udpout:` endpoints, similar in spirit to `mavp2p`. The last ten forwarding targets are kept in fjall and shown in a **Recent** menu.
- Persistent application options with an **Options** menu: for now it contains a font-size slider (10–22px), applied live and stored in fjall.
- Resizable right panel width and right top/bottom split height, using drag handles. These sizes are session-only. When the right panel widens, the map keeps its logical size and is cropped rather than re-laying tiles; it expands again when space grows.
- Live message rate, link bitrate, total message/byte counters and tile status in the top bar.
- VSCode-like left and right activity bars. Both right-pane icon groups stay visible; a bottom-row view opens split mode and tapping the active tab of a pane collapses it. Closing the top pane promotes the bottom pane to a single top pane. Both panes and the main view can be closed, leaving only the CarteUV name, logo and version.
- Persistent map-tile cache backed by fjall. Tiles are keyed by source, zoom, X and Y, so a source/zoom zone can be scanned with a key prefix. The cache lives under the platform cache directory (`~/.cache/carteuv/tiles` on Linux) and can be redirected with `CARTEUV_TILE_CACHE=/path/to/cache`.

## Workspace layout

| Crate | Responsibility |
| --- | --- |
| `carteuv-core` | Crux application: model, events, effects, map projection, view models. No I/O. |
| `carteuv-common-link` | MAVLink transport, decoding, mission and parameter helpers, forwarding fan-out, simulator example. |
| `carteuv-common-scan` | UDP MAVLink port autodetection. |
| `carteuv-common-storage` | Persistent fjall storage for map tiles and recent video sources. |
| `carteuv-common-tiles` | Raster tile downloads and cache lookup. |
| `carteuv-common-video` | GStreamer RTSP/UDP H.264/H.265 capture. |
| `carteuv-common-shell` | Tokio runtime, Crux effect runner, UI subscription and logging. |
| `carteuv-ui-common` | Shared UI formatting and geometry helpers. |
| `carteuv-ui-icons` | Inline SVG activity-tab icons. |
| `carteuv-ui-map` | Map panel, trails, mission rendering and map viewport sizing. |
| `carteuv-ui-panels` | Inspector, messages and parameters panes. |
| `carteuv-ui-video` | Video pane, camera tabs and stream source controls. |
| `carteuv-ui` | Application root: window, top bar, activity bars and component composition. |

The shell feeds decoded MAVLink events into the core and executes the core's effects. The UI crates only dispatch events and render the latest `ViewModel`.

## Build and run

```bash
cargo run -p carteuv-ui
```

The native renderer uses `dioxus-native`/Blitz with the Vello GPU renderer. A Vulkan-capable driver is recommended. The build needs the usual native development packages for Dioxus Native (X11/Wayland, OpenSSL, fonts).

Run the local MAVLink simulator in another terminal:

```bash
cargo run -p carteuv-common-link --example sim
```

The simulator publishes heartbeats, position, GPS1/GPS2, home, attitude, status text, parameters and a short mission on `udpout:127.0.0.1:14550`. It also starts two local video test streams on UDP ports `5600` (H.264) and `5601` (H.265), and responds to arm/disarm, flight-mode commands and mission requests. CarteUV should detect and connect to it automatically. Set `CARTEUV_SIM_PORT` to use another local MAVLink port, `CARTEUV_SIM_VIDEO_PORT` to move the video streams, or `CARTEUV_SIM_VIDEO=0` to skip them. Run only one simulator per port; a second instance is rejected because duplicate streams interleave positions and make the vehicle marker and trails jump.

For an explicit connection without port scanning, set:

```bash
CARTEUV_CONNECTION=udpin:0.0.0.0:14600 cargo run
```

`CARTEUV_NO_AUTOSCAN=1` skips startup scanning while keeping the default connection input.

### Video

The left video view is driven by GStreamer. Tapping **VID** from the map opens
split mode with the map on top and video below; tapping **VID** again collapses
to video-only. The source editor has two camera tabs, each with an editable
source field:

- `rtsp://127.0.0.1:8554/cam1` (CAM1 default)
- `rtsp://127.0.0.1:8554/cam2` (CAM2 default)
- `udp://0.0.0.0:5600` for UDP/RTP input

Use the **H264/H265** button to choose the UDP payload codec (default H.264).
Press **Start** to open that camera, **Restart** to apply a changed source, and
**Stop** to close it. No GStreamer pipeline is opened at startup or merely by
selecting a tab. If both cameras are running, their previews are stacked
vertically in the video pane. The five most recent URLs per camera are stored in
fjall under `CARTEUV_VIDEO_HISTORY` (default `~/.cache/carteuv/video-history`) and
shown as recent-stream buttons. RTSP sources are auto-detected by GStreamer
`decodebin`; the codec button only affects UDP.

The GStreamer runtime must provide `rtspsrc`, `rtp*pay/depay`, `decodebin`,
`videoconvert`, `videoscale`, `videorate` and `jpegenc`, plus an H.264/H.265
decoder (usually `gstreamer1.0-libav` on Linux or the GStreamer runtime from
gstreamer.freedesktop.org on Windows/macOS).

Video is decoded and re-encoded to a small JPEG feed for the Dioxus UI. This
keeps the renderer-independent image path but adds a small amount of CPU and
latency; it is not intended as a low-latency FPV pipeline.

### Packaging

Linux `.deb` and `.rpm` packages can be built locally with:

```bash
cargo install cargo-deb --version 3.8.0 --locked
cargo install cargo-generate-rpm --version 0.21.1 --locked
./scripts/package-linux.sh
```

The packages are written to `target/debian/` and `target/generate-rpm/`.
macOS `.dmg` and Windows NSIS installers use `cargo-packager` (configured in
`carteuv-ui/Cargo.toml`); `.github/workflows/package.yml` builds all platforms
when a `v*` tag is pushed or the workflow is started manually. Packaged
Windows/macOS builds still require a GStreamer runtime to be installed;
GStreamer is not bundled into the installers.

On Windows, build either renderer with:

```powershell
./scripts/package-windows.ps1 -Variant native
./scripts/package-windows.ps1 -Variant webview
```

Installers are written to `dist/native/` or `dist/webview/`. The webview
variant hides the OS window menu bar.

### Webview variant

The UI is renderer-agnostic. To build the desktop webview variant instead of Dioxus Native:

```bash
cargo run -p carteuv-ui --no-default-features --features webview
```

The webview build needs the platform WebView development libraries. Enabling both renderer features at once is a compile error; use `--no-default-features` when selecting `webview` so the backend choice is explicit.

## Controls

- **Connect / Disconnect** toggles the entered address.
- **Scan** searches the standard UDP MAVLink ports and auto-connects.
- **FORWARD** adds `udpout:` fan-out targets. Each received message is re-encoded with its original MAVLink header and sent to every target. **Recent** lists the last ten forwarding targets; selecting one adds it as a target.
- **Options** opens the application options menu. Its font-size slider changes text size live and persists the value across restarts.
- **+ / − / Follow / Fit / OSM-SAT** control the map.
- **Vehicle / GPS1 / GPS2** show or hide each trail.
- **Waypoints / Mission path** show or hide mission waypoints and the line between them independently.
- Parameter group headers fold and expand their parameter list.
- Tapping **VID / MAP** opens split mode or collapses to the tapped view; tapping the active tab closes the main view. Closing everything shows the CarteUV branding screen.
- **CAM1 / CAM2** select a camera tab; edit its URL, choose H.264/H.265 and press **Start** (or **Restart** / **Stop**). Running cameras are stacked vertically. Recent-stream buttons recall the last five URLs.
- The right activity bar always shows both top and bottom pane button groups, even when all panes are closed. A bottom-row view opens split mode, tapping an active tab closes that pane, and closing the top pane promotes the bottom pane to the top button group.
- Drag the right panel's left edge to resize its width, and drag the divider between panes in split mode to change their height. Resizing is runtime-only; the map stays fixed and is clipped when the right panel grows.

## Notes and limitations

- Only UDP is used by the UI right now. The connection string still accepts other transports supported by the `mavlink` crate.
- A connection is confirmed as `connected` only after the first autopilot heartbeat. If no autopilot heartbeat arrives for 10 seconds, the UI returns to `disconnected`. The link latches the first autopilot system/component pair per connection (preferring component 1) so additional heartbeat senders on the same stream cannot retarget the vehicle or repeatedly clear and re-request parameters; it re-latches if the accepted autopilot is silent for 3 seconds.
- Forwarding works on decoded messages rather than raw frames. Sequence numbers and headers are preserved, but any unknown message that the selected dialect cannot decode is not forwarded. Recent forwarding targets are stored in fjall under `CARTEUV_FORWARD_HISTORY` (default `~/.cache/carteuv/forward-history`).
- Application options are stored in fjall under `CARTEUV_SETTINGS` (default `~/.config/carteuv/settings` on Linux). Resizing the right panel and its split panes is deliberately not persisted.
- The map uses the public OpenStreetMap and Esri tile services. Tiles are cached both in memory and on disk, and fetched with bounded concurrency, but a production deployment should use a self-hosted tile source and respect the provider's usage policy.
- The on-disk tile cache is intentionally unbounded. It is non-critical data: delete the cache directory to reclaim disk space.
- The tile cache uses fjall rather than SQL: tiles are opaque blobs addressed by an ordered key, so prefix scans cover source/zoom zones without the schema, migrations or connection-pool overhead of `sqlx`. A relational database would only be worth adding if tile metadata or queryable history becomes necessary. Fjall is a pure-Rust LSM engine, and the cache can be discarded and rebuilt at any time. Existing sled-format cache files are no longer read and can be deleted.
- Mission editing/upload, command execution, joystick control and log recording are intentionally out of scope for this step. Missions are downloaded and displayed read-only.
- Video display is read-only. There is no audio, recording or bundled GStreamer runtime. Sources default to local RTSP and can be changed in each camera tab. Recent source URLs are stored in a disposable fjall database.

## License

MIT
