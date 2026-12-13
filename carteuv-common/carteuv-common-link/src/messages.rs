//! `MAVLink` message field extraction for the inspector.
//!
//! The inspector needs field values, not a debug/JSON dump of the whole enum.
//! We use the generated serde representation to recover the inner data struct,
//! then render each leaf as a plain `name: value` row. Char arrays serialize as
//! strings, so text fields such as `STATUSTEXT.text` and `PARAM_VALUE.param_id`
//! are displayed as text automatically.

use std::sync::Arc;

use carteuv_core::{Event, MessageField, MessageSample};
use mavlink::{Message, dialects::ardupilotmega::MavMessage};
use serde_json::Value;
use tokio::{runtime::Handle, sync::mpsc};

const MESSAGE_FIELD_QUEUE_CAPACITY: usize = 256;

/// A message queued for asynchronous inspector-field extraction.
pub(crate) struct MessageJob {
    pub system_id: u8,
    pub component_id: u8,
    pub message: Arc<MavMessage>,
}

/// Start the inspector-field worker and return its bounded job queue.
///
/// Field extraction happens off the `MAVLink` receive/forward path. If the
/// inspector falls behind, old field updates are dropped rather than slowing
/// down telemetry.
pub(crate) fn start_field_worker(
    events: mpsc::Sender<Event>,
    handle: &Handle,
) -> mpsc::Sender<MessageJob> {
    let (tx, mut rx) = mpsc::channel::<MessageJob>(MESSAGE_FIELD_QUEUE_CAPACITY);

    handle.spawn(async move {
        while let Some(job) = rx.recv().await {
            let sample = MessageSample {
                id: job.message.message_id(),
                name: job.message.message_name().to_owned(),
                system_id: job.system_id,
                component_id: job.component_id,
                fields: extract_fields(&job.message),
            };

            match events.try_send(Event::Message(sample)) {
                Ok(()) => {}
                Err(mpsc::error::TrySendError::Full(_)) => {
                    tracing::debug!("shell event queue full; dropping inspector message");
                }
                // The receiver is gone; stop instead of serializing messages
                // nobody will read.
                Err(mpsc::error::TrySendError::Closed(_)) => break,
            }
        }
    });

    tx
}

fn extract_fields(message: &MavMessage) -> Arc<[MessageField]> {
    let value = match serde_json::to_value(message) {
        Ok(value) => value,
        Err(error) => {
            tracing::debug!(error = ?error, "failed to extract MAVLink message fields");
            return Arc::from(Vec::new());
        }
    };

    let message_name = message.message_name();
    let mut fields = Vec::new();
    flatten(value, message_name, "", &mut fields);
    Arc::from(fields)
}

fn flatten(value: Value, message_name: &str, prefix: &str, fields: &mut Vec<MessageField>) {
    match value {
        Value::Object(map) => {
            // The generated enum is serialized as a single-key object named
            // after the message (and older representations wrap the payload in
            // a `*_DATA` object). Peel those wrappers before collecting fields.
            if map.len() == 1 {
                if let Some((key, value)) = map.into_iter().next() {
                    if key == message_name || key.ends_with("_DATA") {
                        flatten(value, message_name, prefix, fields);
                    } else {
                        let name = if prefix.is_empty() {
                            key
                        } else {
                            format!("{prefix}.{key}")
                        };
                        flatten(value, message_name, &name, fields);
                    }
                }
                return;
            }

            for (key, value) in map {
                // Serde includes the enum tag in the same object as the payload
                // for internally tagged variants. It is not a message field.
                if key == "type" && value.as_str() == Some(message_name) {
                    continue;
                }

                let name = if prefix.is_empty() {
                    key
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(value, message_name, &name, fields);
            }
        }
        Value::Array(values) => {
            let name = if prefix.is_empty() { "value" } else { prefix };
            let text = values
                .into_iter()
                .map(scalar_text)
                .collect::<Vec<_>>()
                .join(", ");
            fields.push(MessageField {
                name: name.to_owned(),
                value: text,
            });
        }
        Value::Null => push_scalar(prefix, "null", fields),
        Value::Bool(value) => push_scalar(prefix, if value { "true" } else { "false" }, fields),
        Value::Number(value) => push_scalar(prefix, &number_text(&value), fields),
        Value::String(value) => push_scalar(prefix, &value, fields),
    }
}

fn push_scalar(prefix: &str, value: &str, fields: &mut Vec<MessageField>) {
    fields.push(MessageField {
        name: if prefix.is_empty() {
            "value".to_owned()
        } else {
            prefix.to_owned()
        },
        value: value.to_owned(),
    });
}

fn scalar_text(value: Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => number_text(&value),
        Value::String(value) => value,
        Value::Array(values) => values
            .into_iter()
            .map(scalar_text)
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(map) => map
            .into_iter()
            .map(|(key, value)| format!("{key}={}", scalar_text(value)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn number_text(value: &serde_json::Number) -> String {
    if let Some(value) = value.as_i64() {
        return value.to_string();
    }
    if let Some(value) = value.as_u64() {
        return value.to_string();
    }
    if let Some(value) = value.as_f64() {
        if value == 0.0 {
            return "0".to_owned();
        }

        let mut text = format!("{value:.4}");
        // Do not render a small non-zero value as "0".
        if text == "0.0000" || text == "-0.0000" {
            return value.to_string();
        }
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        return text;
    }

    value.to_string()
}
