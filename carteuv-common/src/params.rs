//! Parameter decoding, grouping helpers and request construction.

use carteuv_core::ParamValue;
use mavlink::dialects::ardupilotmega::{MavMessage, PARAM_REQUEST_LIST_DATA, PARAM_VALUE_DATA};

use crate::text::{char_array, enum_label};

#[must_use]
pub fn parse_param_value(data: &PARAM_VALUE_DATA) -> Option<ParamValue> {
    let name = char_array(&data.param_id);

    if name.is_empty() {
        return None;
    }

    let group = group_name(&name).to_owned();

    Some(ParamValue {
        name,
        group,
        value: data.param_value,
        value_type: enum_label(&format!("{:?}", data.param_type), "MAV_PARAM_TYPE_"),
        index: data.param_index,
        count: data.param_count,
    })
}

/// Group a parameter by the first segment before `_`, ignoring trailing digits.
///
/// `BATT_AMP_PERVLT`, `BATT4_MONITOR` and `BATT2_CAPACITY` all become `BATT`.
#[must_use]
pub fn group_name(name: &str) -> &str {
    let stem = name.split('_').next().unwrap_or(name);
    let trimmed = stem.trim_end_matches(|character: char| character.is_ascii_digit());

    if trimmed.is_empty() {
        "OTHER"
    } else {
        &name[..trimmed.len()]
    }
}

#[must_use]
pub fn param_request_list_message(target_system: u8, target_component: u8) -> MavMessage {
    MavMessage::PARAM_REQUEST_LIST(PARAM_REQUEST_LIST_DATA {
        target_system,
        target_component,
    })
}
