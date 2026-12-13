# CarteUV feature ideas

Parameter editing is deliberately excluded here; these are other possible future features.

## Done

- [x] **Parameter editing with confirmation** — `PARAM_SET`, pending/confirmed/failed feedback, 3-second timeout.

## Next

- [ ] **Command ACK and failure reporting** — handle `COMMAND_ACK` and `MISSION_ACK`, show success/failure instead of relying on the next heartbeat. *(small–medium)*
- [ ] **Guided actions** — `GOTO`, `RTL`, `LAND`, `TAKEOFF`, `LOITER`/`ORBIT`, change speed/altitude. Wire into a map context menu and a small command panel. *(medium)*
- [ ] **Mission editing + upload** — add/move/delete waypoints, altitude/frame editing, validation, upload progress/retry, mission ACK handling. *(large)*
- [ ] **Pre-arm and health panel** — `SYS_STATUS`, EKF status, GPS fix/satellites, battery health, RC input, pre-arm `STATUSTEXT`, plus alerts for low battery, GPS loss and link loss. *(medium)*
- [ ] **Telemetry logging and replay** — write `.tlog` files, basic replay mode, and autopilot log download. *(medium)*
- [ ] **Settings persistence** — connection URL, forwarding targets, map source/zoom, panel layout, video source/codec. *(small–medium)*
- [ ] **Flight data plots** — altitude, speed, attitude, battery, vibration and EKF innovations over time. *(medium)*
- [ ] **Map operation tools** — coordinate readout/format switching, distance/bearing measurement, “go here”, “insert waypoint here”, trail export to GPX/KML, offline tile management. *(small–medium)*

## Later / larger

- [ ] **Multi-vehicle support** — system/component selector, per-vehicle colours and trails. Significantly affects the core model.
- [ ] **Stream rate / message interval configuration** — `MAV_CMD_SET_MESSAGE_INTERVAL`.
- [ ] **MAVLink console** — send arbitrary commands and inspect replies.
- [ ] **Serial/TCP/Bluetooth connection presets** — currently mostly UDP.
- [ ] **Camera/gimbal control and video recording/snapshot**.
- [ ] **Geofence and rally points**.
- [ ] **Survey/grid mission generator**.
- [ ] **Joystick/gamepad control**.
- [ ] **MAVLink 2 message signing**.
- [ ] **RTK/NTRIP support**.

## Probably not worth it for this project

- Firmware flashing
- Compass/accelerometer/RC/ESC calibration
- PID tuning and autotune
- Full ADS-B/weather/traffic integrations

These are large, autopilot-specific and high-risk. Mission Planner/QGC already cover them well, and they would pull CarteUV away from being a small personal GCS.

## Suggested order

1. Command ACKs
2. Guided actions
3. Mission editing/upload
4. Pre-arm/health panel
