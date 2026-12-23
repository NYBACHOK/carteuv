use std::sync::Arc;

use carteuv_common_shell::Shell;
use carteuv_core::{
    Event, LinkPhase, ParamValue, ParamWriteState, ParamWriteView, RightView, UiEvent, ViewModel,
};
use dioxus::{html::input_data::MouseButton, prelude::*};

use carteuv_ui_common::severity_class;
use carteuv_ui_icons as icons;

#[derive(Debug, Clone, Copy)]
enum RightDrag {
    Width { start_x: f64, start_width: f64 },
    Split { start_y: f64, start_ratio: f64 },
}

#[component]
pub fn RightPanel(
    vm: Arc<ViewModel>,
    right_width: Signal<f64>,
    right_split: Signal<f64>,
    workspace_height: f64,
    max_width: f64,
) -> Element {
    let shell = use_context::<Shell>();
    let mut right_width = right_width;
    let mut right_split = right_split;
    let mut drag = use_signal(|| None::<RightDrag>);
    let right = &vm.right;
    let split = right.split;
    let top = right.top;
    let bottom = right.bottom;
    let open = top != RightView::Closed || bottom != RightView::Closed;
    let width = right_width().clamp(280.0, max_width.max(280.0));
    let split_ratio = right_split().clamp(0.15, 0.85);
    let panel_style = if open {
        format!("flex-basis:{width:.1}px;width:{width:.1}px;")
    } else {
        String::new()
    };
    let top_style = format!("flex:{split_ratio:.3} 1 0%;");
    let bottom_style = format!("flex:{:.3} 1 0%;", 1.0 - split_ratio);
    let drag_mode = drag();

    rsx! {
        aside { class: if open { "right-panel" } else { "right-panel closed" }, style: "{panel_style}",
            if open {
                div { class: "resize-handle resize-width",
                    title: "Drag to resize the right panel",
                    onmousedown: {
                        let mut drag = drag;
                        move |event| {
                            if event.data().trigger_button() != Some(MouseButton::Primary) {
                                return;
                            }
                            let point = event.data().client_coordinates();
                            drag.set(Some(RightDrag::Width {
                                start_x: point.x,
                                start_width: width,
                            }));
                        }
                    },
                }
                div { class: "right-content",
                    if split {
                        div { class: "pane split-top", style: "{top_style}",
                            {pane(top, &vm, &shell)}
                        }
                        div { class: "split-handle",
                            title: "Drag to resize the split panes",
                            onmousedown: {
                                let mut drag = drag;
                                move |event| {
                                    if event.data().trigger_button() != Some(MouseButton::Primary) {
                                        return;
                                    }
                                    let point = event.data().client_coordinates();
                                    drag.set(Some(RightDrag::Split {
                                        start_y: point.y,
                                        start_ratio: split_ratio,
                                    }));
                                }
                            },
                        }
                        div { class: "pane split-bottom", style: "{bottom_style}",
                            {pane(bottom, &vm, &shell)}
                        }
                    } else {
                        div { class: "pane single",
                            {pane(top, &vm, &shell)}
                        }
                    }
                }
            }

            if let Some(active_drag) = drag_mode {
                div {
                    class: if matches!(active_drag, RightDrag::Width { .. }) {
                        "drag-overlay resize-col"
                    } else {
                        "drag-overlay resize-row"
                    },
                    onmousemove: move |event| {
                        let point = event.data().client_coordinates();

                        match active_drag {
                            RightDrag::Width {
                                start_x,
                                start_width,
                            } => {
                                let next = (start_width + start_x - point.x)
                                    .clamp(280.0, max_width.max(280.0));
                                right_width.set(next);
                            }
                            RightDrag::Split {
                                start_y,
                                start_ratio,
                            } => {
                                let next = (start_ratio
                                    + (point.y - start_y) / workspace_height.max(1.0))
                                    .clamp(0.15, 0.85);
                                right_split.set(next);
                            }
                        }
                    },
                    onmouseup: move |_| drag.set(None),
                    onmouseleave: move |_| drag.set(None),
                }
            }

            div { class: "bar right",
                div { class: "bar-group",
                    {view_button("INS", RightView::Inspector, top, true, &shell)}
                    {view_button("MSG", RightView::Messages, top, true, &shell)}
                    {view_button("PAR", RightView::Params, top, true, &shell)}
                }

                div { class: "bar-group",
                    div { class: "bar-divider" }
                    {view_button(
                        "INS",
                        RightView::Inspector,
                        bottom,
                        false,
                        &shell,
                    )}
                    {view_button(
                        "MSG",
                        RightView::Messages,
                        bottom,
                        false,
                        &shell,
                    )}
                    {view_button(
                        "PAR",
                        RightView::Params,
                        bottom,
                        false,
                        &shell,
                    )}
                }
            }
        }
    }
}

fn view_button(
    label: &'static str,
    view: RightView,
    active_view: RightView,
    top: bool,
    shell: &Shell,
) -> Element {
    let shell = shell.clone();
    let active = view == active_view;
    let event = if top {
        UiEvent::RightSelectTop(view)
    } else {
        UiEvent::RightSelectBottom(view)
    };
    let title = if top {
        format!("Top pane: {}", view.label())
    } else {
        format!("Bottom pane: {}", view.label())
    };
    let icon = match view {
        RightView::Inspector => icons::INSPECTOR,
        RightView::Messages => icons::MESSAGES,
        RightView::Params => icons::PARAMS,
        RightView::Closed => "",
    };
    let has_icon = !icon.is_empty();

    rsx! {
        button {
            class: if active { "bar-btn active" } else { "bar-btn" },
            title: "{title}",
            onclick: move |_| shell.dispatch(Event::Ui(event.clone())),
            if has_icon {
                span { class: "bar-icon", dangerous_inner_html: icon }
            }
            span { "{label}" }
        }
    }
}

fn pane(view: RightView, vm: &ViewModel, shell: &Shell) -> Element {
    rsx! {
        div { class: "pane-header",
            span { class: "pane-title", "{view.label()}" }
            {pane_controls(view, vm, shell)}
        }
        div { class: "pane-body",
            {pane_body(view, vm, shell)}
        }
    }
}

fn pane_controls(view: RightView, vm: &ViewModel, shell: &Shell) -> Element {
    match view {
        RightView::Inspector => {
            let shell_input = shell.clone();
            let shell_pause = shell.clone();
            let shell_clear = shell.clone();
            let paused = vm.inspector.paused;
            let filter = vm.inspector.filter.clone();

            rsx! {
                input {
                    class: "input filter",
                    r#type: "text",
                    value: "{filter}",
                    placeholder: "filter",
                    oninput: move |event| {
                        shell_input.dispatch(Event::Ui(UiEvent::InspectorFilterChanged(event.value())));
                    }
                }
                button {
                    class: if paused { "button compact active" } else { "button compact" },
                    onclick: move |_| shell_pause.dispatch(Event::Ui(UiEvent::InspectorPauseToggle)),
                    if paused { "Resume" } else { "Pause" }
                }
                button {
                    class: "button compact",
                    onclick: move |_| shell_clear.dispatch(Event::Ui(UiEvent::InspectorClear)),
                    "Clear"
                }
                span { class: "count", "{vm.inspector.messages.len()} types" }
            }
        }
        RightView::Messages => {
            rsx! {
                span { class: "count", "{vm.statustexts.len()}" }
                if let LinkPhase::Connected = vm.connection.phase {
                    span { class: "live", "live" }
                }
            }
        }
        RightView::Closed => rsx! {},
        RightView::Params => {
            let shell_filter = shell.clone();
            let shell_request = shell.clone();
            let filter = vm.param_filter.clone();

            rsx! {
                input {
                    class: "input filter",
                    r#type: "text",
                    value: "{filter}",
                    placeholder: "filter parameters (NAV or NAV&GAS)",
                    oninput: move |event| {
                        shell_filter.dispatch(Event::Ui(UiEvent::ParamFilterChanged(event.value())));
                    }
                }
                button {
                    class: "button compact",
                    onclick: move |_| shell_request.dispatch(Event::Ui(UiEvent::RequestParams)),
                    "Request"
                }
                span { class: "count", "{vm.param_count} params" }
            }
        }
    }
}

fn pane_body(view: RightView, vm: &ViewModel, shell: &Shell) -> Element {
    match view {
        RightView::Inspector => inspector_body(vm, shell),
        RightView::Messages => messages_body(vm),
        RightView::Params => params_body(vm, shell),
        RightView::Closed => rsx! {},
    }
}

fn inspector_body(vm: &ViewModel, shell: &Shell) -> Element {
    let selected_name = vm
        .inspector
        .selected
        .as_ref()
        .map(|message| message.name.as_str());

    rsx! {
        div { class: "inspector",
            div { class: "inspector-list",
                if vm.inspector.messages.is_empty() {
                    div { class: "empty",
                        if vm.inspector.paused {
                            "Inspector is paused"
                        } else {
                            "Waiting for MAVLink messages"
                        }
                    }
                }
                for message in vm.inspector.messages.iter() {
                    div {
                        key: "{message.name}",
                        class: if selected_name == Some(message.name.as_str()) { "msg-row active" } else { "msg-row" },
                        onclick: {
                            let shell = shell.clone();
                            let name = message.name.clone();
                            move |_| shell.dispatch(Event::Ui(UiEvent::InspectorSelect(name.clone())))
                        },
                        span { class: "msg-name", "{message.name}" }
                        span { class: "msg-meta", "#{message.id} ×{message.count}" }
                    }
                }
            }

            div { class: "inspector-detail",
                if let Some(selected) = &vm.inspector.selected {
                    div { class: "detail-title", "{selected.name}  #{selected.id}" }
                    div { class: "detail-meta",
                        "sys {selected.system_id} · comp {selected.component_id} · {selected.count} received"
                    }
                    div { class: "fields",
                        for field in selected.fields.iter() {
                            div { class: "field-row", key: "{field.name}",
                                span { class: "field-name", "{field.name}" }
                                span { class: "field-value", "{field.value}" }
                            }
                        }
                    }
                } else {
                    div { class: "empty", "Select a message type to inspect its latest values" }
                }
            }
        }
    }
}

fn messages_body(vm: &ViewModel) -> Element {
    rsx! {
        if vm.statustexts.is_empty() {
            div { class: "empty", "No STATUSTEXT messages yet" }
        }
        for status in vm.statustexts.iter() {
            div { class: "text-row", key: "{status.id}",
                span { class: "text-time", "{status.timestamp}" }
                span { class: severity_class(&status.severity), "{status.severity}" }
                span { "{status.text}" }
            }
        }
    }
}

fn params_body(vm: &ViewModel, shell: &Shell) -> Element {
    let writable = vm.connection.phase == LinkPhase::Connected;

    rsx! {
        if vm.param_count == 0 {
            div { class: "empty",
                "No parameters loaded. Press Request, or connect to request PARAM_LIST automatically."
            }
        }
        for group in vm.param_groups.iter() {
            div { class: "param-group", key: "{group.name}",
                button {
                    class: "param-group-title",
                    title: if group.collapsed { "Expand parameter group" } else { "Collapse parameter group" },
                    onclick: {
                        let shell = shell.clone();
                        let name = group.name.clone();
                        move |_| shell.dispatch(Event::Ui(UiEvent::ToggleParamGroup(name.clone())))
                    },
                    span { class: "param-group-caret",
                        if group.collapsed { "▸" } else { "▾" }
                    }
                    span { "{group.name}" }
                    span { class: "count", "{group.params.len()}" }
                }
                if !group.collapsed {
                    for param in group.params.iter() {
                        ParamRow {
                            key: "{param.name}",
                            param: param.clone(),
                            write: vm.param_writes.get(&param.name).copied(),
                            writable,
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ParamRow(param: ParamValue, write: Option<ParamWriteView>, writable: bool) -> Element {
    let shell = use_context::<Shell>();
    let state = write.map(|write| write.state);
    let pending = state == Some(ParamWriteState::Pending);
    let mut draft = use_signal(|| param.value.to_string());
    let mut dirty = use_signal(|| false);
    let mut invalid = use_signal(|| false);

    use_effect(use_reactive(
        (&param.value, &state),
        move |(value, state)| {
            // Do not overwrite an in-progress edit, and keep the attempted text
            // visible after a failed write so it can be corrected.
            if !matches!(
                state,
                Some(ParamWriteState::Pending | ParamWriteState::Failed)
            ) && !*dirty.peek()
            {
                draft.set(value.to_string());
            }
        },
    ));

    let failed = state == Some(ParamWriteState::Failed) && !dirty();
    let row_class = if failed {
        "list-row param-row failed"
    } else {
        "list-row param-row"
    };
    let input_class = if invalid() {
        "input param-input invalid"
    } else {
        "input param-input"
    };

    rsx! {
        div { class: row_class,
            span { class: "param-name", "{param.name}" }
            span { class: "param-value-edit",
                input {
                    class: input_class,
                    r#type: "text",
                    value: "{draft}",
                    spellcheck: "false",
                    readonly: pending || !writable,
                    aria_label: "{param.name}",
                    oninput: move |event| {
                        draft.set(event.value());
                        dirty.set(true);
                        invalid.set(false);
                    },
                    onkeydown: {
                        let shell = shell.clone();
                        let name = param.name.clone();
                        let current = param.value;
                        move |event| {
                            if writable
                                && !pending
                                && dirty()
                                && event.key() == Key::Named(NamedKey::Enter)
                            {
                                match dispatch_param(&shell, &name, &draft(), current) {
                                    ParamSubmit::Accepted => {
                                        invalid.set(false);
                                        dirty.set(false);
                                    }
                                    ParamSubmit::Unchanged => {
                                        invalid.set(false);
                                        dirty.set(false);
                                        draft.set(current.to_string());
                                    }
                                    ParamSubmit::Invalid => invalid.set(true),
                                }
                            }
                        }
                    },
                    onblur: {
                        let shell = shell.clone();
                        let name = param.name.clone();
                        let current = param.value;
                        move |_| {
                            if writable && !pending && dirty() {
                                match dispatch_param(&shell, &name, &draft(), current) {
                                    ParamSubmit::Accepted => {
                                        invalid.set(false);
                                        dirty.set(false);
                                    }
                                    ParamSubmit::Unchanged => {
                                        invalid.set(false);
                                        dirty.set(false);
                                        draft.set(current.to_string());
                                    }
                                    ParamSubmit::Invalid => invalid.set(true),
                                }
                            }
                        }
                    },
                }
                if pending {
                    span { class: "param-state pending", title: "Waiting for vehicle confirmation", "…" }
                } else if state == Some(ParamWriteState::Confirmed) && !dirty() {
                    span { class: "param-state confirmed", title: "Vehicle confirmed the new value", "✓" }
                } else if state == Some(ParamWriteState::Failed) && !dirty() {
                    span { class: "param-state failed", title: "Vehicle did not report the new value", "✕" }
                }
                span { class: "muted", "{param.value_type}" }
            }
        }
    }
}

enum ParamSubmit {
    Accepted,
    Unchanged,
    Invalid,
}

fn dispatch_param(shell: &Shell, name: &str, raw: &str, current: f32) -> ParamSubmit {
    let Ok(value) = raw.trim().parse::<f32>() else {
        return ParamSubmit::Invalid;
    };

    if !value.is_finite() {
        return ParamSubmit::Invalid;
    }

    if value.to_bits() == current.to_bits() {
        return ParamSubmit::Unchanged;
    }

    shell.dispatch(Event::Ui(UiEvent::SetParam {
        name: name.to_owned(),
        value,
    }));
    ParamSubmit::Accepted
}
