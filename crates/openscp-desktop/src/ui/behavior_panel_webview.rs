//! A private offscreen COM apartment for SCRUI. No host objects, downloads,
//! window creation, user navigation, network resources or game commands.
//! Content paths are opaque indices into panel_library's read-only allowlist.
use super::{Document, Frame, Job, Request, Value};
use anyhow::{Context, Result, anyhow, bail, ensure};
use panel_windows::{
    Win32::{
        Foundation::{HWND, RECT},
        System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, STREAM_SEEK_END,
            STREAM_SEEK_SET,
        },
        UI::{Shell::SHCreateMemStream, WindowsAndMessaging::*},
    },
    core::{HSTRING, Interface, PCWSTR, PWSTR, w},
};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};
use webview2_com::{
    CapturePreviewCompletedHandler, CoTaskMemPWSTR, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DownloadStartingEventHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler,
};

const PAGE: &str = "https://preview.openscp.invalid/";
const BRIDGE: &str = r#"<script>
// Keep layout and text measurement active, but paint only after all
// images, fonts and the final viewport bounds agree. This avoids partial
// gradient repaints from the previous selection during asynchronous decode.
chrome.webview.addEventListener("message",event=>{
  if(event.data?.type==="panel-present"){
    document.documentElement.style.opacity="";
    return;
  }
  document.documentElement.style.opacity="0";
  window.postMessage(event.data,"*");
});
window.addEventListener("message",async event=>{
  const msg=event.data;
  if(event.source!==window || msg?.type!=="panel-report")return;
  await Promise.all(Array.from(document.images,img=>img.decode().catch(()=>{})));
  await document.fonts.ready;
  chrome.webview.postMessage(msg);
});
window.addEventListener("error",e=>chrome.webview.postMessage({type:"panel-fault",error:e.message}));
window.addEventListener("load",()=>chrome.webview.postMessage({type:"panel-loaded"}));
</script>"#;
fn pump() {
    // This thread owns no application windows. Only dispatch its STA callbacks.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
fn wait<T>(rx: &Receiver<T>) -> Result<T> {
    let start = Instant::now();
    loop {
        pump();
        match rx.recv_timeout(Duration::from_millis(3)) {
            Ok(data) => return Ok(data),
            Err(RecvTimeoutError::Disconnected) => bail!("PANEL_ENGINE_DISCONNECTED"),
            Err(RecvTimeoutError::Timeout) => ensure!(
                start.elapsed() < Duration::from_secs(25),
                "PANEL_ENGINE_TIMEOUT"
            ),
        }
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}
struct Host(HWND);
impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
struct Controller(ICoreWebView2Controller);
impl Drop for Controller {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Close();
        }
    }
}
fn initialize(host: &Host, root: &Path) -> Result<(ICoreWebView2Environment, Controller)> {
    std::fs::create_dir_all(root)?;
    let (profile_tx, profile_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    // All COM values, handlers and HWNDs stay on this one owning thread.
    unsafe {
        let opts = CoreWebView2EnvironmentOptions::default();
        opts.set_additional_browser_arguments("--disable-background-networking --disable-component-update --disable-background-timer-throttling --disable-renderer-backgrounding".to_owned());
        let opts: ICoreWebView2EnvironmentOptions = opts.into();
        let profile = HSTRING::from(root.as_os_str());
        let create = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |status, value| {
                let _ = profile_tx.send(status.map(|_| value));
                Ok(())
            },
        ));
        CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &profile, &opts, &create)?;
        let environment = wait(&profile_rx)??.context("PANEL_ENVIRONMENT")?;
        let modern = environment.cast::<ICoreWebView2Environment10>()?;
        let options = modern.CreateCoreWebView2ControllerOptions()?;
        options.SetIsInPrivateModeEnabled(true)?;
        let cb =
            CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |status, value| {
                let _ = done_tx.send(status.map(|_| value));
                Ok(())
            }));
        modern.CreateCoreWebView2ControllerWithOptions(host.0, &options, &cb)?;
        let ctl = Controller(wait(&done_rx)??.context("PANEL_CONTROLLER")?);
        let raster = ctl.0.cast::<ICoreWebView2Controller3>()?;
        raster.SetShouldDetectMonitorScaleChanges(false)?;
        raster.SetRasterizationScale(1.)?;
        ctl.0
            .cast::<ICoreWebView2Controller2>()?
            .SetDefaultBackgroundColor(COREWEBVIEW2_COLOR::default())?;
        ctl.0.SetBounds(RECT {
            left: 0,
            top: 0,
            right: 648,
            bottom: 900,
        })?;
        ctl.0.SetIsVisible(true)?;
        Ok((environment, ctl))
    }
}
fn configure(
    env: ICoreWebView2Environment,
    view: &ICoreWebView2,
    mut doc: Document,
) -> Result<Receiver<Value>> {
    doc.html.push_str(BRIDGE);
    let (tx, rx) = mpsc::channel();
    unsafe {
        let config = view.Settings()?;
        config.SetAreDefaultContextMenusEnabled(false)?;
        config.SetAreDevToolsEnabled(false)?;
        config.SetAreDefaultScriptDialogsEnabled(false)?;
        config.SetIsStatusBarEnabled(false)?;
        config.SetAreHostObjectsAllowed(false)?;
        config.SetIsZoomControlEnabled(false)?;
        let mut token = 0;
        view.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, e| {
                if let Some(e) = e {
                    e.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, e| {
                if let Some(e) = e {
                    e.SetHandled(true)?
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, e| {
                if let Some(e) = e {
                    e.SetCancel(true)?
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, e| {
                if let Some(e) = e {
                    let mut ptr = PWSTR::null();
                    e.Uri(&mut ptr)?;
                    e.SetCancel(CoTaskMemPWSTR::from(ptr).to_string() != PAGE)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        view.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move|_,e|{
            let Some(e)=e else{return Ok(())};
            let mut ptr=PWSTR::null();
            e.Request()?.Uri(&mut ptr)?;
            let url=CoTaskMemPWSTR::from(ptr).to_string();
            let asset=url.strip_prefix(PAGE).and_then(|s|s.strip_prefix("res/")).and_then(|s|s.parse::<usize>().ok()).and_then(|i|doc.assets.get(i));
            let bytes;
            let (content,mime,status):(&[u8],_,_)=if url==PAGE{
                (doc.html.as_bytes(),"text/html; charset=utf-8",200)
            }else if let Some(path)=asset && let Ok(data)=std::fs::read(path){
                bytes=data;
                let mime=match path.extension().and_then(|s|s.to_str()){
                    Some("gif")=>"image/gif",Some("png")=>"image/png",Some("css")=>"text/css",_=>"application/json"
                };
                (&bytes,mime,200)
            }else{(&[],"text/plain",404)};
            let stream=SHCreateMemStream(Some(content));
            let headers=HSTRING::from(format!("Content-Type: {mime}\r\nContent-Security-Policy: default-src 'none'; connect-src 'self'; img-src 'self' data: blob:; font-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'unsafe-inline' 'unsafe-eval'; base-uri 'none'; form-action 'none'\r\nCache-Control: no-store\r\n"));
            let response=env.CreateWebResourceResponse(stream.as_ref(),status,if status==200{w!("OK")}else{w!("Not Found")},&headers)?;
            e.SetResponse(&response)?;
            Ok(())
        })),&mut token)?;
        view.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(e) = args {
                    let mut ptr = PWSTR::null();
                    e.WebMessageAsJson(&mut ptr)?;
                    if let Ok(data) =
                        serde_json::from_str::<Value>(&CoTaskMemPWSTR::from(ptr).to_string())
                    {
                        let _ = tx.send(data);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.Navigate(&HSTRING::from(PAGE))?;
    }
    Ok(rx)
}
fn capture(view: &ICoreWebView2, width: u32, height: u32) -> Result<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    let raw = unsafe {
        let stream = SHCreateMemStream(None).context("PANEL_IMAGE_STREAM")?;
        let cb = CapturePreviewCompletedHandler::create(Box::new(move |status| {
            let _ = tx.send(status);
            Ok(())
        }));
        view.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &cb)?;
        wait(&rx)??;
        let mut end = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut end))?;
        ensure!(end > 0 && end < 48 * 1024 * 1024, "PANEL_IMAGE_SIZE");
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; end as usize];
        let mut read = 0;
        stream
            .Read(bytes.as_mut_ptr().cast(), end as u32, Some(&mut read))
            .ok()?;
        ensure!(u64::from(read) == end, "PANEL_IMAGE_TRUNCATED");
        bytes
    };
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(&raw))
        .with_guessed_format()?
        .into_dimensions()?;
    ensure!(
        w == width + 48 && h == height + 48,
        "PANEL_IMAGE_CLIPPED {w}x{h}"
    );
    Ok(raw)
}
fn receive(rx: &Receiver<Value>, kind: &str) -> Result<Value> {
    let msg = wait(rx)?;
    if msg["type"] == "panel-fault" {
        bail!("{}", msg["error"])
    }
    ensure!(msg["type"] == kind, "PANEL_UNEXPECTED_MESSAGE");
    Ok(msg)
}
fn render(
    view: &ICoreWebView2,
    ctl: &Controller,
    lib: &Value,
    rx: &Receiver<Value>,
    request: Request,
) -> Result<Frame> {
    let (options, slots) = request.resolve(lib).map_err(|e| anyhow!(e))?;
    unsafe {
        view.PostWebMessageAsJson(&HSTRING::from(options.to_string()))?;
    }
    let mut reply = receive(rx, "panel-report")?;
    let report = reply["report"].take();
    if let Some(error) = report["error"].as_str() {
        bail!("{error}")
    }
    let axis = |i: usize| report["dimensions"][i].as_f64().unwrap_or_default().ceil() as u32;
    let (w, h) = (axis(0), axis(1));
    ensure!(
        w > 0 && w <= 2048 && h > 0 && h <= 8192,
        "PANEL_INVALID_BOUNDS"
    );
    unsafe {
        ctl.0.SetBounds(RECT {
            left: 0,
            top: 0,
            right: (w + 48) as i32,
            bottom: (h + 48) as i32,
        })?;
        view.PostWebMessageAsJson(&HSTRING::from(r#"{"type":"panel-present"}"#))?;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(55) {
        pump();
        std::thread::sleep(Duration::from_millis(3));
    }
    let pixels = capture(view, w, h)?;
    Ok(Frame {
        pixels,
        slots,
        report,
    })
}
fn run(lib: &Value, doc: Document, profile: &Path, jobs: &Receiver<Job>) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let _apartment = Apartment;
    // A hidden, non-activating parent. The controller's surface is composited
    // only into CapturePreview; it never becomes a visible application window.
    let host = Host(unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("OpenSCP panel preview"),
            WS_POPUP,
            0,
            0,
            648,
            900,
            None,
            None,
            None,
            None,
        )?
    });
    let (env, ctl) = initialize(&host, profile)?;
    let view = unsafe { ctl.0.CoreWebView2()? };
    let events = configure(env, &view, doc)?;
    receive(&events, "panel-loaded")?;
    loop {
        pump();
        match jobs.recv_timeout(Duration::from_millis(100)) {
            Ok((req, tx)) => {
                let _ = tx.send(render(&view, &ctl, lib, &events, req).map_err(|e| e.to_string()));
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}
pub(super) fn serve(
    lib: &Value,
    doc: Document,
    profile: &Path,
    jobs: &Receiver<Job>,
) -> Result<(), String> {
    run(lib, doc, profile, jobs).map_err(|e| format!("PANEL_NATIVE_PREVIEW {e:#}"))
}
