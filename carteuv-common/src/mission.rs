//! Mission protocol helpers.

use carteuv_core::{GeoPoint, MissionItem};
use mavlink::dialects::ardupilotmega::{
    MISSION_ACK_DATA, MISSION_COUNT_DATA, MISSION_ITEM_INT_DATA, MISSION_REQUEST_INT_DATA,
    MISSION_REQUEST_LIST_DATA, MavFrame, MavMessage, MavMissionResult,
};

#[must_use]
pub fn request_list_message(target_system: u8, target_component: u8) -> MavMessage {
    MavMessage::MISSION_REQUEST_LIST(MISSION_REQUEST_LIST_DATA {
        target_system,
        target_component,
    })
}

#[must_use]
pub fn request_item_message(target_system: u8, target_component: u8, seq: u16) -> MavMessage {
    MavMessage::MISSION_REQUEST_INT(MISSION_REQUEST_INT_DATA {
        seq,
        target_system,
        target_component,
    })
}

#[must_use]
pub fn count_message(count: u16, target_system: u8, target_component: u8) -> MavMessage {
    MavMessage::MISSION_COUNT(MISSION_COUNT_DATA {
        count,
        target_system,
        target_component,
    })
}

#[must_use]
pub fn ack_message(target_system: u8, target_component: u8) -> MavMessage {
    MavMessage::MISSION_ACK(MISSION_ACK_DATA {
        target_system,
        target_component,
        mavtype: MavMissionResult::MAV_MISSION_ACCEPTED,
    })
}

/// Convert an integer mission item into a map item.
///
/// Only geographic frames encode `x`/`y` as degrees * 1e7. Command-only and
/// local-frame items are skipped so they do not add a marker at null island.
///
/// The `*_INT` frame variants are deprecated in favor of the plain variants but
/// are still emitted by existing vehicles for `MISSION_ITEM_INT`.
#[allow(deprecated)]
#[must_use]
pub fn item_from_int(data: &MISSION_ITEM_INT_DATA) -> Option<MissionItem> {
    if !matches!(
        data.frame,
        MavFrame::MAV_FRAME_GLOBAL
            | MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT
            | MavFrame::MAV_FRAME_GLOBAL_INT
            | MavFrame::MAV_FRAME_GLOBAL_RELATIVE_ALT_INT
            | MavFrame::MAV_FRAME_GLOBAL_TERRAIN_ALT
            | MavFrame::MAV_FRAME_GLOBAL_TERRAIN_ALT_INT
    ) {
        return None;
    }

    if data.x == 0 && data.y == 0 {
        return None;
    }

    let point = GeoPoint::new(
        f64::from(data.x) / 10_000_000.0,
        f64::from(data.y) / 10_000_000.0,
        f64::from(data.z),
    );

    point.is_valid().then_some(MissionItem {
        seq: data.seq,
        point,
    })
}
