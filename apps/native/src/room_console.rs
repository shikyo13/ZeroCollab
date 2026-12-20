//! Supplemental room surfaces using the signed-in room's own renderer.
//! The parent sends credentials once by pipe. Its EOF ends the child view.
use anyhow::{Context, Result, ensure};
use std::io::{BufRead, Read};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use webview2_com::{
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows_core::{HSTRING, PWSTR, w};
use wry::{NewWindowResponse, WebViewBuilder, WebViewExtWindows};

// Attach to document requests before the first navigation. The renderer may
// reload or change views. A one-shot navigation header does not cover reloads.
// No token in the URL, static assets, redirects to a different host or profile.
fn attach_room(web: &wry::WebView, root: String, token: &str) -> Result<()> {
    let key = HSTRING::from(token);
    let filter = HSTRING::from(format!("{root}*"));
    let mut cookie = 0;
    // SAFETY: The controller and its events live on this window's UI thread.
    // The callback owns its data and takes the COM-allocated URI exactly once.
    unsafe {
        let core = web.controller().CoreWebView2()?;
        core.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT)?;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(event) = args {
                    let request = event.Request()?;
                    let mut raw = PWSTR::null();
                    request.Uri(&mut raw)?;
                    let uri = take_pwstr(raw);
                    if uri.split(['?', '#']).next() == Some(root.as_str()) {
                        let headers = request.Headers()?;
                        headers.SetHeader(w!("X-Session-Token"), &key)?;
                        headers.SetHeader(w!("X-ZeroCollab-Native"), w!("1"))?;
                    }
                }
                Ok(())
            })),
            &mut cookie,
        )?;
    }
    Ok(())
}
pub fn run() -> Result<()> {
    let mut line = String::new();
    std::io::stdin().lock().take(1025).read_line(&mut line)?;
    ensure!(line.len() <= 1024, "Invalid handoff");
    let seed: serde_json::Value = serde_json::from_str(&line)?;
    let port: u16 = seed["port"].as_u64().context("Missing port")?.try_into()?;
    let token = seed["token"].as_str().context("Missing session")?;
    ensure!(
        port >= 1024 && token.len() == 64 && token.bytes().all(|c| c.is_ascii_hexdigit()),
        "Bad room identity"
    );
    let origin = format!("http://127.0.0.1:{port}");
    let view = seed["view"]
        .as_str()
        .filter(|v| {
            matches!(
                *v,
                "board" | "team" | "live" | "motion" | "activity" | "chat" | "server" | "projects"
            )
        })
        .unwrap_or("chat");
    let events = EventLoopBuilder::<()>::with_user_event().build();
    let proxy = events.create_proxy();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read(&mut [0]);
        let _ = proxy.send_event(());
    });
    let window = WindowBuilder::new()
        .with_title("ZeroCollab • Room tools")
        .with_inner_size(tao::dpi::LogicalSize::new(1370., 838.))
        .with_maximized(true)
        .build(&events)?;
    let bootstrap = format!(
        r#"if (window===window.top && location.origin==='{origin}' && location.pathname==='/') {{
        Object.defineProperty(window,'__SESSION_TOKEN__',{{value:'{token}',configurable:false,writable:false}});
    }}"#
    );
    let root = format!("{origin}/");
    let mut ctx = wry::WebContext::new(Some(
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Profile missing")?)
            .join("ZeroCollab-Native/RoomView"),
    ));
    let web = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_incognito(true)
        .with_devtools(false)
        .with_initialization_script_for_main_only(bootstrap, true)
        .with_navigation_handler(move |url| url.split(['?', '#']).next() == Some(root.as_str()))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .build(&window)
        .context("Start the room tools with WebView2")?;
    attach_room(&web, format!("{origin}/"), token).context("Attach managed room")?;
    web.load_url(&format!("{origin}/?view={view}"))?;
    events.run(move |event, _, flow| {
        let _keep = (&window, &web, &ctx);
        *flow = ControlFlow::Wait;
        if matches!(
            event,
            Event::UserEvent(())
                | Event::WindowEvent {
                    event: WindowEvent::CloseRequested,
                    ..
                }
        ) {
            *flow = ControlFlow::Exit;
        }
    })
}
