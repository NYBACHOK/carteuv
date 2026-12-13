//! Small helpers for `MAVLink` fixed-size strings and enum labels.

use mavlink::types::CharArray;

#[must_use]
pub fn char_array<const N: usize>(value: &CharArray<N>) -> String {
    let mut text = String::from_utf8_lossy(value.as_slice()).into_owned();
    let trimmed_len = text.trim_end_matches('\0').trim_end().len();
    text.truncate(trimmed_len);
    text
}

pub(crate) fn enum_label(value: &str, prefix: &str) -> String {
    value.strip_prefix(prefix).unwrap_or(value).to_owned()
}
