#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod archive;
mod bediz;
mod canvas;
mod chrome;
mod crop;
mod decode;
mod desktop;
mod file_ops;
mod gallery;
mod i18n;
mod layout;
#[cfg(target_os = "macos")]
mod mac_open;
#[cfg(mac_app_store)]
mod mac_store;
mod metadata;
#[cfg(target_os = "windows")]
mod open_with_windows;
mod output;
mod path_list;
mod printing;
pub(crate) const APP_NAME: &str = if cfg!(mac_app_store) {
    "Seyir Store"
} else if cfg!(feature = "preview") {
    "Seyir Preview"
} else {
    "Seyir"
};
#[cfg(any(windows, test))]
mod launch_group;
#[cfg(any(windows, test))]
mod review;
mod theme;
#[cfg_attr(
    all(
        target_os = "macos",
        any(mac_app_store, not(feature = "github-updates"))
    ),
    path = "updates/offline.rs"
)]
mod updates;
mod viewer;
mod work;

use eframe::{NativeOptions, UserEvent, egui};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use winit::event_loop::EventLoop;

// Enable the platform graphics backends for eframe’s wgpu renderer.
use wgpu as _;

type OpenQueue = Arc<Mutex<VecDeque<PathBuf>>>;

fn main() -> eframe::Result {
    #[cfg(target_os = "windows")]
    open_with_windows::run_if_requested();

    let files: OpenQueue = Arc::new(Mutex::new(
        std::env::args_os()
            .skip(1)
            .filter(|arg| !arg.to_string_lossy().starts_with("-psn_"))
            .map(PathBuf::from)
            .collect(),
    ));
    #[cfg(windows)]
    if let Some(root) = path_list::config_path("launch")
        && let Ok(mut paths) = files.lock()
        && !paths.is_empty()
        && paths
            .iter()
            .all(|p| p.is_absolute() && decode::recognized_path(p))
        && matches!(launch_group::gather(&root, &mut paths), Ok(false))
    {
        return Ok(());
    }
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    #[cfg(windows)]
    viewer::native_menu::install_alt_hook(&mut builder);
    let event_loop = builder.build()?;
    let wake = event_loop.create_proxy();
    #[cfg(target_os = "macos")]
    if let Err(error) = mac_open::register(files.clone(), wake) {
        eprintln!("{error}");
    }
    #[cfg(not(target_os = "macos"))]
    drop(wake);
    let options = NativeOptions {
        #[cfg(mac_app_store)]
        persistence_path: path_list::config_path("window.ron"),
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title(concat!("Seyir ", env!("CARGO_PKG_VERSION")))
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/seyir.png"))
                    .expect("Seyir icon is a valid PNG"),
            )
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([680.0, 420.0]),
        ..Default::default()
    };
    let mut app = eframe::create_native(
        APP_NAME,
        options,
        Box::new(|context| {
            #[cfg(target_os = "macos")]
            mac_open::set_context(&context.egui_ctx);
            let mut viewer = viewer::Viewer::new(context, files);
            viewer.install_native_menu(context)?;
            Ok(Box::new(viewer))
        }),
        &event_loop,
    );
    event_loop.run_app(&mut app)?;
    Ok(())
}
