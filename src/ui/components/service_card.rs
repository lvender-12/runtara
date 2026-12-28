use gpui::{App, ClickEvent, IntoElement, Window, div, prelude::*, px, rgb};
use std::time::Duration;

use super::{context_menu::context_menu, service_toggle::service_toggle};
use crate::package::downloader::{DownloadProgress, ExtractionProgress};

pub struct ServiceCard {
    pub index: usize,
    pub name: &'static str,
    pub version: Option<String>,
    pub installed: bool,
    pub downloaded: bool,
    pub checksum_verified: bool,
    pub downloading: bool,
    pub installing: bool,
    pub removing: bool,
    pub progress: Option<DownloadProgress>,
    pub extraction_progress: Option<ExtractionProgress>,
    pub running: bool,
    pub running_for: Option<Duration>,
    pub port: Option<u16>,
    pub service_transitioning: bool,
    pub menu_open: bool,
}

pub fn service_card(
    service: ServiceCard,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_menu_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_install: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_open_folder: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_menu_dismiss: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let status = if service.downloading {
        ("Downloading", rgb(0x7657d5))
    } else if service.running {
        ("Running", rgb(0x5ec99a))
    } else if service.installed && !service.checksum_verified {
        ("Installed · unverified", rgb(0xb27a35))
    } else if service.installed {
        ("Installed", rgb(0x477b64))
    } else if service.downloaded && !service.checksum_verified {
        ("Downloaded · unverified", rgb(0xb27a35))
    } else if service.downloaded {
        ("Downloaded", rgb(0x477b64))
    } else if !service.installed {
        ("Not downloaded", rgb(0x85838d))
    } else {
        ("Stopped", rgb(0x77747f))
    };
    let version = service
        .version
        .unwrap_or_else(|| "Not downloaded".to_owned());
    let progress_label =
        service.progress.map(
            |progress| match progress.total_bytes.filter(|total| *total > 0) {
                Some(total) => {
                    let percent = progress.received_bytes.saturating_mul(100) / total;
                    format!("Downloading {}%", percent.min(100))
                }
                None => format!("Downloading {}", format_bytes(progress.received_bytes)),
            },
        );
    let extraction_label = service.extraction_progress.map(|progress| {
        format!(
            "Extracting {}/{}",
            progress.processed_entries, progress.total_entries
        )
    });
    let status_label = if service.downloading {
        if service.removing {
            "Removing...".to_owned()
        } else if service.installing {
            extraction_label.unwrap_or_else(|| "Preparing extraction...".to_owned())
        } else {
            progress_label.unwrap_or_else(|| "Connecting...".to_owned())
        }
    } else if service.running {
        match service.port {
            Some(port) => format!(
                "Running · {} · Port {port}",
                format_uptime(service.running_for.unwrap_or_default())
            ),
            None => format!(
                "Running - {}",
                format_uptime(service.running_for.unwrap_or_default())
            ),
        }
    } else {
        status.0.to_owned()
    };

    let row = div()
        .flex()
        .items_center()
        .h(px(44.0))
        .gap_3()
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .justify_center()
                .gap_0p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(service.name),
                )
                .child(div().text_xs().text_color(rgb(0x77747f)).child(version)),
        )
        .child(
            div()
                .w(px(165.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_2()
                .child(div().size_1p5().rounded_full().bg(status.1))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_xs()
                        .text_color(status.1)
                        .child(status_label),
                ),
        )
        .child(service_toggle(
            service.index,
            service.installed,
            service.running,
            service.service_transitioning,
            on_toggle,
        ))
        .child(
            div()
                .id(format!("service-menu-trigger-{}", service.index))
                .size(px(30.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .rounded_md()
                .text_base()
                .text_color(rgb(0x65626c))
                .hover(|style| style.bg(rgb(0xe9e7ec)))
                .child("...")
                .on_click(on_menu_toggle),
        );

    let card = div()
        .relative()
        .flex()
        .flex_col()
        .border_b_1()
        .border_color(rgb(0xe0dee4))
        .child(row);

    if service.menu_open {
        card.child(gpui::deferred(context_menu(
            service.index,
            service.installed,
            service.downloaded,
            service.running,
            on_install,
            on_open_folder,
            on_remove,
            on_menu_dismiss,
        )))
    } else {
        card
    }
}

fn format_uptime(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let seconds = seconds % 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m {seconds}s")
    } else {
        format!("{seconds}s")
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
