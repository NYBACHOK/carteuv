pub const APP_CSS: &str = r#"
* { box-sizing: border-box; }
html, body { margin: 0; padding: 0; width: 100%; height: 100%; overflow: hidden; background: #0b0e14; color: #cbd5e1; font-family: sans-serif; font-size: 13px; }
.app { width: 100vw; height: 100vh; min-height: 100vh; display: flex; flex-direction: column; background: #0b0e14; overflow: hidden; }
.topbar { display: flex; flex-direction: column; background: #0d1117; border-bottom: 1px solid #1f2937; }
.topbar-row { min-height: 48px; display: flex; align-items: center; gap: 8px; padding: 0 10px; }
.topbar-row.secondary { min-height: 38px; border-top: 1px solid #111827; }
.brand { display: flex; flex-direction: column; min-width: 86px; }
.brand-title { font-weight: 700; letter-spacing: 1.2px; color: #e2e8f0; font-size: 13px; }
.brand-sub { color: #64748b; font-size: 9px; letter-spacing: 1px; }
.input { background: #111827; border: 1px solid #1f2937; border-radius: 6px; color: #e2e8f0; padding: 6px 8px; font-size: 12px; outline: none; }
.input:focus { border-color: #3b82f6; }
.input.connection { width: 250px; font-family: monospace; font-size: 11px; }
.input.proxy { width: 230px; font-family: monospace; font-size: 11px; }
.input.filter { flex: 1; min-width: 60px; }
.button { background: #111827; border: 1px solid #1f2937; border-radius: 6px; color: #cbd5e1; padding: 6px 10px; font-size: 11px; cursor: pointer; }
.button:hover { background: #1f2937; }
.button:active { background: #1e293b; }
.button.active { background: #1d4ed8; border-color: #3b82f6; color: #ffffff; }
.button.primary { background: #2563eb; border-color: #3b82f6; color: #ffffff; }
.button.danger { border-color: #7f1d1d; color: #fca5a5; }
.button.compact { padding: 4px 7px; }
.status { display: flex; align-items: center; gap: 6px; padding: 5px 10px; border: 1px solid #1f2937; border-radius: 999px; background: #0b1220; font-size: 10px; color: #94a3b8; white-space: nowrap; max-width: 250px; overflow: hidden; }
.dot { width: 8px; height: 8px; border-radius: 50%; background: #64748b; flex-shrink: 0; }
.dot.connected { background: #22c55e; }
.dot.error { background: #ef4444; }
.dot.scanning, .dot.connecting, .dot.disconnecting { background: #f59e0b; }
.chip { display: flex; align-items: center; gap: 4px; background: #111827; border: 1px solid #1f2937; border-radius: 999px; padding: 2px 4px 2px 7px; font-size: 9px; color: #94a3b8; white-space: nowrap; }
.chip button { background: none; border: none; color: #94a3b8; cursor: pointer; font-size: 11px; padding: 0 2px; }
.chip button:hover { color: #f87171; }
.spacer { flex: 1; }
.metrics { display: flex; gap: 14px; font-size: 10px; color: #94a3b8; white-space: nowrap; }
.metric-value { color: #e2e8f0; font-family: monospace; }
.workspace { flex: 1; display: flex; min-height: 0; }
.bar { width: 46px; background: #0d1117; border-right: 1px solid #1f2937; display: flex; flex-direction: column; align-items: center; padding: 8px 0; gap: 6px; flex-shrink: 0; }
.bar.right { border-right: none; border-left: 1px solid #1f2937; justify-content: space-between; }
.bar-group { display: flex; flex-direction: column; gap: 6px; align-items: center; }
.bar-divider { width: 24px; height: 1px; background: #1f2937; margin: 2px 0; }
.bar-btn { width: 32px; height: 32px; border-radius: 6px; border: 1px solid transparent; background: transparent; color: #64748b; font-size: 9px; cursor: pointer; padding: 0; }
.bar-btn:hover { background: #111827; color: #cbd5e1; }
.bar-btn.active { background: #1e293b; border-color: #334155; color: #93c5fd; }
.bar-btn.split { color: #94a3b8; font-size: 8px; }
.map { flex: 1; position: relative; overflow: hidden; background: #0f172a; min-width: 0; }
.map-svg { width: 100%; height: 100%; display: block; }
.map-controls { position: absolute; top: 10px; right: 10px; display: flex; gap: 4px; }
.map-btn { background: #0d1117cc; border: 1px solid #1f2937; border-radius: 6px; color: #cbd5e1; padding: 5px 8px; font-size: 10px; cursor: pointer; }
.map-btn:hover { background: #1f2937; }
.map-btn.active { border-color: #3b82f6; color: #93c5fd; }
.map-layers { position: absolute; left: 10px; bottom: 10px; display: flex; flex-direction: column; gap: 6px; background: #0d1117cc; border: 1px solid #1f2937; border-radius: 8px; padding: 8px; }
.layer { display: flex; align-items: center; gap: 6px; font-size: 10px; color: #94a3b8; cursor: pointer; background: none; border: none; padding: 0; }
.layer.off { color: #475569; }
.layer-dot { width: 14px; height: 3px; border-radius: 2px; }
.attribution { position: absolute; right: 10px; bottom: 10px; font-size: 9px; color: #94a3b8; background: #0b1220aa; padding: 2px 6px; border-radius: 4px; }
.map-status { position: absolute; left: 10px; top: 10px; font-size: 9px; color: #94a3b8; background: #0b1220aa; padding: 3px 8px; border-radius: 4px; font-family: monospace; }
.map-empty { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); background: #0b1220ee; border: 1px solid #1f2937; border-radius: 10px; padding: 14px 22px; text-align: center; }
.map-empty-title { color: #e2e8f0; font-weight: 600; font-size: 12px; margin-bottom: 4px; }
.map-empty-text { color: #64748b; font-size: 10px; }
.right-panel { width: 470px; min-width: 260px; display: flex; background: #0b0e14; flex-shrink: 0; }
.right-content { flex: 1; display: flex; flex-direction: column; min-width: 0; }
.pane { display: flex; flex-direction: column; min-height: 0; overflow: hidden; }
.pane.split-top { flex: 1.05; border-bottom: 2px solid #1f2937; }
.pane.split-bottom { flex: 0.95; }
.pane.single { flex: 1; }
.pane-header { display: flex; align-items: center; gap: 6px; padding: 5px 8px; background: #0d1117; border-bottom: 1px solid #1f2937; font-size: 10px; color: #94a3b8; min-height: 32px; }
.pane-title { font-weight: 600; color: #cbd5e1; white-space: nowrap; }
.pane-body { flex: 1; overflow: auto; min-height: 0; }
.inspector { display: flex; height: 100%; min-height: 0; }
.inspector-list { width: 47%; border-right: 1px solid #1f2937; overflow: auto; }
.inspector-detail { flex: 1; overflow: auto; padding: 8px; }
.msg-row { display: flex; justify-content: space-between; gap: 6px; padding: 4px 8px; border-bottom: 1px solid #111827; cursor: pointer; font-size: 10px; }
.msg-row:hover { background: #111827; }
.msg-row.active { background: #1e293b; }
.msg-name { color: #cbd5e1; white-space: nowrap; overflow: hidden; }
.msg-meta { color: #64748b; font-size: 9px; white-space: nowrap; }
.detail-title { color: #93c5fd; font-weight: 600; font-size: 11px; margin-bottom: 6px; }
.detail-meta { color: #64748b; font-size: 9px; margin-bottom: 8px; }
pre.fields { margin: 0; white-space: pre-wrap; word-break: break-word; color: #94a3b8; font-size: 9px; font-family: monospace; }
.list-row { padding: 5px 8px; border-bottom: 1px solid #111827; font-size: 10px; display: flex; justify-content: space-between; gap: 8px; }
.list-row .muted { color: #64748b; }
.list-row .value { color: #e2e8f0; font-family: monospace; }
.text-row { padding: 5px 8px; border-bottom: 1px solid #111827; font-size: 10px; display: flex; gap: 8px; }
.text-time { color: #64748b; font-size: 9px; white-space: nowrap; }
.sev-ERROR, .sev-CRITICAL, .sev-ALERT, .sev-EMERGENCY { color: #f87171; }
.sev-WARNING { color: #fbbf24; }
.sev-NOTICE, .sev-INFO { color: #93c5fd; }
.sev-DEBUG { color: #64748b; }
.empty { padding: 16px; color: #64748b; font-size: 10px; text-align: center; }
.count { color: #64748b; font-size: 9px; }
"#;
