//! Inline SVG icons, one file per icon and included at compile time.

mod files {
    include!("icons/map.rs");
    include!("icons/video.rs");
    include!("icons/inspector.rs");
    include!("icons/messages.rs");
    include!("icons/params.rs");
    include!("icons/camera.rs");
}

pub use files::{CAMERA, INSPECTOR, MAP, MESSAGES, PARAMS, VIDEO};
