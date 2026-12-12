//! Small helpers for `MAVLink` fixed-size strings and enum labels.

use mavlink::types::CharArray;

pub(crate) fn char_array<const N: usize>(value: &CharArray<N>) -> String {
    String::from_utf8_lossy(value.as_slice())
        .trim_end_matches('\0')
        .trim()
        .to_owned()
}

pub(crate) fn enum_label(value: &str, prefix: &str) -> String {
    value.strip_prefix(prefix).unwrap_or(value).to_owned()
}
