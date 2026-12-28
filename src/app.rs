use std::time::Duration;

use gpui::{App, AppContext, Bounds, TaskExt, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;
use tokio::runtime::Builder;

use crate::{
    core::state::AppState, process::manager::ProcessManager, ui::dashboard::Dashboard,
};

pub fn run() {
    let tokio_runtime = Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to create the application Tokio runtime");
    let tokio_handle = tokio_runtime.handle().clone();
    // Keep the manager alive past the GPUI event loop so we can finish stopping
    // services after quit handlers hit GPUI's ~200ms SHUTDOWN_TIMEOUT.
    let processes = ProcessManager::default();

    {
        let processes = processes.clone();
        application().run(move |cx: &mut App| {
            let quit_processes = processes.clone();
            let state = AppState::new(tokio_handle, processes);
            cx.set_global(state);
            cx.on_app_quit(move |_| {
                let processes = quit_processes.clone();
                async move {
                    if let Err(error) = processes.stop_all().await {
                        eprintln!("could not stop all services during shutdown: {error}");
                    }
                }
            })
            .detach();
            cx.activate(true);
            let initial_bounds = Bounds::centered(None, size(px(600.0), px(420.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(initial_bounds)),
                window_min_size: Some(size(px(560.0), px(380.0))),
                ..WindowOptions::default()
            };
            cx.open_window(options, |_, cx| cx.new(Dashboard::new))
                .detach_and_log_err(cx);
        });
    }

    processes.shutdown_blocking(&tokio_runtime, Duration::from_secs(10));
    drop(processes);
    drop(tokio_runtime);
}
