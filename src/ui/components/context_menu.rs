use gpui::{App, ClickEvent, IntoElement, Window, div, prelude::*, px, rgb};

#[allow(clippy::too_many_arguments)]
pub fn context_menu(
    service_index: usize,
    installed: bool,
    downloaded: bool,
    running: bool,
    on_install: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_open_folder: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let mut menu = div()
        .absolute()
        .top(px(38.0))
        .right(px(8.0))
        .w(px(190.0))
        .flex()
        .flex_col()
        .gap_1()
        .rounded_lg()
        .border_1()
        .border_color(rgb(0xd9d7de))
        .bg(rgb(0xfaf9fc))
        .p_1()
        .shadow_lg()
        .on_mouse_down_out(on_dismiss);

    if installed {
        menu = menu.child(menu_item(
            service_index,
            "Open Folder",
            false,
            on_open_folder,
        ));
        if running {
            menu = menu.child(menu_item(
                service_index,
                "Remove · stop service first",
                true,
                |_, _, _| {},
            ));
        } else {
            menu = menu.child(menu_item(service_index, "Remove", false, on_remove));
        }
    } else if downloaded {
        menu = menu.child(menu_item(
            service_index,
            "Extract / Install",
            false,
            on_install,
        ));
    } else {
        menu = menu.child(menu_item(
            service_index,
            "Download / Install",
            false,
            on_install,
        ));
    }

    menu
}

fn menu_item(
    service_index: usize,
    label: &'static str,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let item = div()
        .id(format!("service-{service_index}-menu-item-{label}"))
        .rounded_sm()
        .px_3()
        .py_2()
        .text_sm()
        .text_color(if disabled {
            rgb(0x777580)
        } else {
            rgb(0x302e35)
        })
        .child(label);

    if disabled {
        item.opacity(0.45)
    } else {
        item.cursor_pointer()
            .hover(|style| style.bg(rgb(0xf1eff4)))
            .on_click(on_click)
    }
}
