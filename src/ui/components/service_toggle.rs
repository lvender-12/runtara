use gpui::{App, ClickEvent, IntoElement, Window, div, prelude::*, rgb};

pub fn service_toggle(
    id: usize,
    installed: bool,
    running: bool,
    busy: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let label = if busy {
        "..."
    } else if running {
        "ON"
    } else {
        "OFF"
    };
    let track_color = if running {
        rgb(0x7657d5)
    } else {
        rgb(0xdad8df)
    };

    let control = div()
        .id(format!("service-toggle-{id}"))
        .w(gpui::px(44.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .bg(track_color)
        .px_3()
        .py_1()
        .text_xs()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(if running {
            rgb(0xffffff)
        } else {
            rgb(0x57545e)
        })
        .child(label);

    if installed && !busy {
        control.cursor_pointer().on_click(on_toggle)
    } else {
        control.opacity(0.4)
    }
}
