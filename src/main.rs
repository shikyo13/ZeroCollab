#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use anyhow::{Context, Result, bail};
use eframe::egui;
use std::{
    io::{BufRead, Read},
    path::PathBuf,
};
use zerocollab::{session::Source, studio::Studio};

// Check the actual executable's resolved features. The preview harness enables
// graphics backends transitively, so a test-only guard can miss a broken build.
const _: () = assert!(
    !wgpu::Instance::enabled_backend_features().is_empty(),
    "ZeroCollab requires a graphics backend for this target"
);

fn source() -> Result<Source> {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|s| s.to_str()) {
        Some("--room-pipe") => {
            let mut line = String::new();
            std::io::stdin().lock().take(1024).read_line(&mut line)?;
            let v: serde_json::Value = serde_json::from_str(&line)?;
            let port = v["port"].as_u64().context("Missing port")?.try_into()?;
            let token = v["token"].as_str().context("Missing login")?.to_string();
            Ok(Source::Hosted { port, token })
        }
        Some(op @ ("--managed-room" | "--new-room")) => Ok(Source::Room {
            path: PathBuf::from(args.next().context("Select a room folder")?),
            create: op == "--new-room",
        }),
        Some("--workspace") => Ok(Source::Local(PathBuf::from(
            args.next().context("Provide a .zcwork file")?,
        ))),
        mode @ (None | Some("--personal")) => {
            let base = std::env::var_os("LOCALAPPDATA")
                .or_else(|| std::env::var_os("XDG_DATA_HOME"))
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".local/share")))
                .context("No local data folder")?;
            let base = zerocollab::data_root(base);
            std::fs::create_dir_all(&base)?;
            if mode.is_some() {
                return Ok(Source::Local(base.join("Workspace.zcwork")));
            }
            let path = base.join("Team");
            Ok(Source::Room {
                create: !path.try_exists()?,
                path,
            })
        }
        _ => bail!("Use --workspace <path.zcwork>, --managed-room <folder> or --new-room <folder>"),
    }
}
#[cfg(windows)]
fn reference() -> Result<()> {
    use tao::{
        event::{Event, WindowEvent},
        event_loop::{ControlFlow, EventLoopBuilder},
        window::WindowBuilder,
    };
    use wry::{NewWindowResponse, WebViewBuilder};
    use zerocollab::providers::reference_url;
    let mut uri = String::new();
    std::io::stdin()
        .lock()
        .take(4100)
        .read_to_string(&mut uri)?;
    anyhow::ensure!(reference_url(&uri), "Expected an HTTPS address");
    let events = EventLoopBuilder::<String>::with_user_event().build();
    let proxy = events.create_proxy();
    let window = WindowBuilder::new()
        .with_title("ZeroCollab • Web reference")
        .with_inner_size(tao::dpi::LogicalSize::new(760., 830.))
        .build(&events)?;
    let mut ctx = wry::WebContext::new(Some(
        zerocollab::data_root(std::env::var_os("LOCALAPPDATA").context("Profile missing")?)
            .join("References"),
    ));
    let web = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_incognito(true)
        .with_devtools(false)
        .with_navigation_handler(move |url| {
            if !reference_url(&url) {
                return false;
            }
            let _ = proxy.send_event(url);
            true
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .build(&window)?;
    web.load_url(&uri)?;
    events.run(move |event, _, flow| {
        let _keep = (&web, &ctx);
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            Event::UserEvent(url) => window.set_title(&format!("Web reference   •   {url}")),
            _ => {}
        }
    })
}
fn main() -> Result<()> {
    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--reference")) {
        return reference();
    }
    #[cfg(windows)]
    {
        use zerocollab::workspace::room::release::deploy;
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() == Some(std::ffi::OsStr::new("--apply-release")) {
            let project = PathBuf::from(args.next().context("Missing release project")?);
            let id = args.next().context("Missing deployment")?;
            let pid = args.next().context("Missing desktop process")?;
            return deploy::apply(&project, &id.to_string_lossy(), pid.to_string_lossy().parse()?);
        }
        if let Err(e) = deploy::cleanup() {
            eprintln!("Update cleanup failed: {e:#}");
        }
    }
    let Some(app) = Studio::open(source()?) else {
        std::process::exit(zerocollab::one_window::SHOWN_ALREADY);
    };
    let options = eframe::NativeOptions {
        centered: true,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1390., 842.])
            .with_min_inner_size([620., 440.]),
        ..Default::default()
    };
    let start = move |cc: &eframe::CreationContext<'_>| {
        app.shown_in(cc);
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("ZeroCollab", options, Box::new(start))
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}
