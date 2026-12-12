//! Mission protocol helpers.

use carteuv_core::MissionItem;
use mavlink::dialects::ardupilotmega::{
    MISSION_COUNT_DATA, MISSION_ITEM_INT_DATA, MISSION_REQUEST_INT_DATA, MISSION_REQUEST_LIST_DATA,
    MavMessage,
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

/// Convert an integer mission item into a map item.
///
/// Command-only items (for example `DO_SET_SERVO`) have no position and are
/// skipped so they do not add a marker at null island.
#[must_use]
pub fn item_from_int(data: &MISSION_ITEM_INT_DATA) -> Option<MissionItem> {
    if data.x == 0 && data.y == 0 {
        return None;
    }

    Some(MissionItem {
        seq: data.seq,
        point: carteuv_core::GeoPoint::new(
            f64::from(data.x) / 10_000_000.0,
            f64::from(data.y) / 10_000_000.0,
            f64::from(data.z),
        ),
    })
}
