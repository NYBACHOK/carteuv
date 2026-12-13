use std::fmt::Write as _;

use carteuv_core::{LinkPhase, Stats};

#[must_use]
pub fn message_rate(stats: Stats) -> String {
    format!("{:.0} msg/s", stats.messages_per_sec)
}

#[must_use]
pub fn bitrate(stats: Stats) -> String {
    let bits = stats.bits_per_sec();

    if bits >= 999_950.0 {
        format!("{:.1} Mbit/s", bits / 1_000_000.0)
    } else if bits >= 999.5 {
        format!("{:.1} kbit/s", bits / 1_000.0)
    } else {
        format!("{bits:.0} bit/s")
    }
}

#[must_use]
pub fn phase_class(phase: LinkPhase) -> &'static str {
    match phase {
        LinkPhase::Connected => "connected",
        LinkPhase::Error => "error",
        LinkPhase::Scanning => "scanning",
        LinkPhase::Connecting => "connecting",
        LinkPhase::Disconnecting => "disconnecting",
        LinkPhase::Disconnected => "",
    }
}

#[must_use]
pub fn severity_class(severity: &str) -> String {
    format!("sev-{}", severity.to_ascii_uppercase())
}

#[must_use]
pub fn format_value(value: f32) -> String {
    if !value.is_finite() {
        return format!("{value}");
    }

    if value == 0.0 {
        return "0".to_owned();
    }

    if value.fract() == 0.0 && value.abs() < 1_000_000.0 {
        format!("{value:.0}")
    } else if value.abs() < 1e-4 {
        format!("{value}")
    } else {
        let mut text = format!("{value:.4}");
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        text
    }
}

#[must_use]
pub fn trail_points(points: &[(f64, f64)]) -> String {
    let mut text = String::with_capacity(points.len() * 12);

    for (x, y) in points {
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        let _ = write!(text, "{x:.1},{y:.1} ");
    }

    text
}

#[allow(clippy::cast_precision_loss)]
#[must_use]
pub fn bytes(value: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;

    let value = value as f64;
    let kib = value / KIB;

    if kib >= 1023.95 {
        format!("{:.1} MiB", value / MIB)
    } else if value >= KIB {
        format!("{kib:.1} KiB")
    } else {
        format!("{value:.0} B")
    }
}
