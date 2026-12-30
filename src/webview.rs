//! On-demand WebView2 host for the Fluent 2 settings window.
//! Created only when the settings window opens and destroyed when hidden so
//! background desktop playback incurs 0 MB WebView2 memory overhead.

use crate::{catalog, model, pack};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::{Mutex, OnceLock},
};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_COLOR, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, CreateCoreWebView2EnvironmentWithOptions,
        ICoreWebView2, ICoreWebView2_3, ICoreWebView2Controller, ICoreWebView2Controller2,
        ICoreWebView2Environment, ICoreWebView2Settings3,
    },
    TrySuspendCompletedHandler, WebMessageReceivedEventHandler, WebResourceRequestedEventHandler,
    take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{HWND as WinHwnd, RECT as WinRect},
        UI::Shell::SHCreateMemStream,
    },
    core::{Interface, PCWSTR, PWSTR, w},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::{GetClientRect, PostMessageW},
};

const EMBEDDED_UI_HTML: &[u8] = include_bytes!("../ui/dist/index.html");
const VIRTUAL_HOST: &str = "atmosphere.app";

pub fn sync_cover_files<'a>(ids: impl IntoIterator<Item = &'a str>) {
    let cover_dir = model::path("ui-cache").join("cover");
    if std::fs::create_dir_all(&cover_dir).is_err() {
        return;
    }
    for raw in ids {
        let key = if raw.is_empty() { "mountain" } else { raw };
        if !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            continue;
        }
        let target = cover_dir.join(format!("{key}.webp"));
        if target.metadata().is_ok_and(|m| m.len() > 0) {
            continue;
        }
        if let Some(bytes) = resolve_cover_webp(key) {
            let _ = std::fs::write(&target, &bytes);
        }
    }
}

fn ensure_ui_cache_dir() -> Option<std::path::PathBuf> {
    let dir = model::path("ui-cache");
    std::fs::create_dir_all(&dir).ok()?;
    let target = dir.join("index.html");
    let tag_path = dir.join("index.crc");
    let want_tag = format!(
        "{}-{}",
        EMBEDDED_UI_HTML.len(),
        crc32fast::hash(EMBEDDED_UI_HTML)
    );
    let current_tag = std::fs::read_to_string(&tag_path).unwrap_or_default();
    if current_tag != want_tag || !target.is_file() {
        std::fs::write(&target, EMBEDDED_UI_HTML).ok()?;
        let _ = std::fs::write(&tag_path, want_tag);
    }
    sync_cover_files([
        "mountain",
        "lighthouse-coast",
        "alpine-meadow",
        "forbidden-city-corner-tower",
    ]);
    Some(dir)
}

struct Inner {
    hwnd: HWND,
    msg_id: u32,
    generation: u64,
    creating: bool,
    painted: bool,
    suspended: bool,
    failed: bool,
    env: Option<ICoreWebView2Environment>,
    controller: Option<ICoreWebView2Controller>,
    webview: Option<ICoreWebView2>,
    incoming: VecDeque<String>,
}

pub struct WebViewHost {
    inner: Rc<RefCell<Inner>>,
}

impl WebViewHost {
    pub fn new(hwnd: HWND, msg_id: u32) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner {
                hwnd,
                msg_id,
                generation: 0,
                creating: false,
                painted: false,
                suspended: false,
                failed: false,
                env: None,
                controller: None,
                webview: None,
                incoming: VecDeque::new(),
            })),
        }
    }

    pub fn is_warm(&self) -> bool {
        let st = self.inner.borrow();
        st.controller.is_some() && st.webview.is_some() && st.painted
    }

    pub fn mark_painted(&self) {
        self.inner.borrow_mut().painted = true;
    }

    pub fn take_failed(&self) -> bool {
        let mut st = self.inner.borrow_mut();
        std::mem::take(&mut st.failed)
    }

    pub unsafe fn suspend(&self) {
        let (controller, webview) = {
            let mut st = self.inner.borrow_mut();
            if st.suspended {
                return;
            }
            st.suspended = true;
            (st.controller.clone(), st.webview.clone())
        };
        if let Some(ctrl) = controller {
            let _ = ctrl.SetIsVisible(false);
        }
        if let Some(wv) = webview
            && let Ok(wv3) = wv.cast::<ICoreWebView2_3>()
        {
            let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = wv3.TrySuspend(&handler);
        }
    }

    pub unsafe fn resume(&self) {
        let (hwnd, controller, webview) = {
            let mut st = self.inner.borrow_mut();
            st.suspended = false;
            (st.hwnd, st.controller.clone(), st.webview.clone())
        };
        if let Some(wv) = webview
            && let Ok(wv3) = wv.cast::<ICoreWebView2_3>()
        {
            let _ = wv3.Resume();
        }
        if let Some(ctrl) = controller {
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc);
            let _ = ctrl.SetBounds(WinRect {
                left: 0,
                top: 0,
                right: rc.right.max(1),
                bottom: rc.bottom.max(1),
            });
            let _ = ctrl.SetIsVisible(true);
        }
    }

    pub unsafe fn ensure_created(&self) {
        if self.inner.borrow().controller.is_some() {
            self.resume();
            return;
        }
        let (hwnd, generation) = {
            let mut st = self.inner.borrow_mut();
            if st.controller.is_some() || st.creating {
                return;
            }
            st.creating = true;
            st.painted = false;
            st.suspended = false;
            st.failed = false;
            st.generation = st.generation.wrapping_add(1);
            (st.hwnd, st.generation)
        };

        let user_data = model::path("webview2");
        let _ = std::fs::create_dir_all(&user_data);
        let user_data_w: Vec<u16> = user_data
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain([0])
            .collect();

        let inner_env = Rc::clone(&self.inner);
        let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |hr, env_opt| {
                if hr.is_err() {
                    let mut st = inner_env.borrow_mut();
                    if st.generation == generation {
                        st.creating = false;
                        st.failed = true;
                    }
                    eprintln!("WebView2 环境初始化失败: {hr:?}");
                    return Ok(());
                }
                let Some(env) = env_opt else {
                    let mut st = inner_env.borrow_mut();
                    if st.generation == generation {
                        st.creating = false;
                        st.failed = true;
                    }
                    return Ok(());
                };
                if inner_env.borrow().generation != generation {
                    return Ok(());
                }
                inner_env.borrow_mut().env = Some(env.clone());

                let inner_ctrl = Rc::clone(&inner_env);
                let env_for_req = env.clone();
                let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |hr, ctrl_opt| {
                        if hr.is_err() {
                            let mut st = inner_ctrl.borrow_mut();
                            if st.generation == generation {
                                st.creating = false;
                                st.failed = true;
                            }
                            eprintln!("WebView2 控制器创建失败: {hr:?}");
                            return Ok(());
                        }
                        let Some(controller) = ctrl_opt else {
                            let mut st = inner_ctrl.borrow_mut();
                            if st.generation == generation {
                                st.creating = false;
                                st.failed = true;
                            }
                            return Ok(());
                        };
                        if inner_ctrl.borrow().generation != generation {
                            let _ = controller.Close();
                            return Ok(());
                        }

                        // Match Windows 11 Mica Light (#F3F3F3) to prevent any white flash.
                        if let Ok(ctrl2) = controller.cast::<ICoreWebView2Controller2>() {
                            let _ = ctrl2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                                A: 255,
                                R: 243,
                                G: 243,
                                B: 243,
                            });
                        }

                        let mut rc = RECT::default();
                        GetClientRect(hwnd, &mut rc);
                        let _ = controller.SetBounds(WinRect {
                            left: rc.left,
                            top: rc.top,
                            right: rc.right,
                            bottom: rc.bottom,
                        });
                        let _ = controller.SetIsVisible(true);

                        let Ok(webview) = controller.CoreWebView2() else {
                            let _ = controller.Close();
                            let mut st = inner_ctrl.borrow_mut();
                            if st.generation == generation {
                                st.creating = false;
                                st.failed = true;
                            }
                            return Ok(());
                        };

                        if let Ok(settings) = webview.Settings() {
                            let _ = settings.SetAreDefaultContextMenusEnabled(false);
                            let _ = settings.SetAreDevToolsEnabled(cfg!(debug_assertions));
                            let _ = settings.SetIsZoomControlEnabled(false);
                            let _ = settings.SetIsStatusBarEnabled(false);
                            if let Ok(s3) = settings.cast::<ICoreWebView2Settings3>() {
                                let _ = s3.SetAreBrowserAcceleratorKeysEnabled(false);
                            }
                        }

                        // Map virtual host to local UI cache so WebView2 bypasses DNS/mDNS/WPAD
                        // proxy stalls and enables Chromium's on-disk V8 bytecode cache.
                        let mut mapped_folder = false;
                        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>()
                            && let Some(ui_dir) = ensure_ui_cache_dir()
                        {
                            let dir_w: Vec<u16> = ui_dir
                                .as_os_str()
                                .to_string_lossy()
                                .encode_utf16()
                                .chain([0])
                                .collect();
                            if wv3
                                .SetVirtualHostNameToFolderMapping(
                                    w!("atmosphere.app"),
                                    PCWSTR(dir_w.as_ptr()),
                                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
                                )
                                .is_ok()
                            {
                                mapped_folder = true;
                            }
                        }

                        if !mapped_folder {
                            let _ = webview.AddWebResourceRequestedFilter(
                                w!("https://atmosphere.app/*"),
                                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                            );
                            let mut res_token = 0i64;
                            let env_cb = env_for_req.clone();
                            let _ = webview.add_WebResourceRequested(
                                &WebResourceRequestedEventHandler::create(Box::new(
                                    move |_, args_opt| {
                                        let Some(args) = args_opt else {
                                            return Ok(());
                                        };
                                        let Ok(req) = args.Request() else {
                                            return Ok(());
                                        };
                                        let mut uri_raw = PWSTR::null();
                                        if req.Uri(&mut uri_raw).is_err() {
                                            return Ok(());
                                        }
                                        let uri = take_pwstr(uri_raw);
                                        let (status, reason, headers, body) =
                                            serve_virtual_uri(&uri);
                                        if let Some(stream) = SHCreateMemStream(Some(&body)) {
                                            let headers_w: Vec<u16> =
                                                headers.encode_utf16().chain([0]).collect();
                                            let reason_w: Vec<u16> =
                                                reason.encode_utf16().chain([0]).collect();
                                            if let Ok(resp) = env_cb.CreateWebResourceResponse(
                                                &stream,
                                                status,
                                                PCWSTR(reason_w.as_ptr()),
                                                PCWSTR(headers_w.as_ptr()),
                                            ) {
                                                let _ = args.SetResponse(&resp);
                                            }
                                        }
                                        Ok(())
                                    },
                                )),
                                &mut res_token,
                            );
                        }

                        let inner_msg = Rc::clone(&inner_ctrl);
                        let mut msg_token = 0i64;
                        let _ = webview.add_WebMessageReceived(
                            &WebMessageReceivedEventHandler::create(Box::new(
                                move |_, args_opt| {
                                    let Some(args) = args_opt else {
                                        return Ok(());
                                    };
                                    let mut raw = PWSTR::null();
                                    if args.WebMessageAsJson(&mut raw).is_ok() {
                                        let text = take_pwstr(raw);
                                        let (target_hwnd, msg_id) = {
                                            let mut st = inner_msg.borrow_mut();
                                            st.incoming.push_back(text);
                                            (st.hwnd, st.msg_id)
                                        };
                                        PostMessageW(target_hwnd, msg_id, 0, 0);
                                    }
                                    Ok(())
                                },
                            )),
                            &mut msg_token,
                        );

                        let _ = webview.Navigate(w!("https://atmosphere.app/index.html"));

                        {
                            let mut st = inner_ctrl.borrow_mut();
                            st.creating = false;
                            st.controller = Some(controller);
                            st.webview = Some(webview);
                        }
                        Ok(())
                    },
                ));

                if let Err(err) = env.CreateCoreWebView2Controller(WinHwnd(hwnd), &ctrl_handler) {
                    let mut st = inner_env.borrow_mut();
                    if st.generation == generation {
                        st.creating = false;
                        st.failed = true;
                    }
                    eprintln!("WebView2 控制器调用失败: {err}");
                }
                Ok(())
            },
        ));

        if let Err(err) = CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            PCWSTR(user_data_w.as_ptr()),
            None,
            &env_handler,
        ) {
            let mut st = self.inner.borrow_mut();
            if st.generation == generation {
                st.creating = false;
                st.failed = true;
            }
            eprintln!("CreateCoreWebView2EnvironmentWithOptions 失败: {err}");
        }
    }

    pub unsafe fn resize(&self, w: i32, h: i32) {
        if let Some(ctrl) = &self.inner.borrow().controller {
            let _ = ctrl.SetBounds(WinRect {
                left: 0,
                top: 0,
                right: w.max(1),
                bottom: h.max(1),
            });
        }
    }

    pub unsafe fn post_state(&self, json: String) {
        let st = self.inner.borrow();
        if let Some(wv) = &st.webview {
            let wide: Vec<u16> = json.encode_utf16().chain([0]).collect();
            let _ = wv.PostWebMessageAsJson(PCWSTR(wide.as_ptr()));
        }
    }

    pub fn take_messages(&self) -> Vec<String> {
        let mut st = self.inner.borrow_mut();
        st.incoming.drain(..).collect()
    }

    pub unsafe fn close(&self) {
        let mut st = self.inner.borrow_mut();
        st.generation = st.generation.wrapping_add(1);
        st.creating = false;
        st.painted = false;
        st.suspended = false;
        st.incoming.clear();
        st.webview = None;
        if let Some(ctrl) = st.controller.take() {
            let _ = ctrl.Close();
        }
        st.env = None;
    }
}

impl Drop for WebViewHost {
    fn drop(&mut self) {
        unsafe { self.close() };
    }
}

fn serve_virtual_uri(uri: &str) -> (i32, &'static str, &'static str, Vec<u8>) {
    let prefix = format!("https://{VIRTUAL_HOST}");
    let path = uri
        .strip_prefix(&prefix)
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/");
    if path == "/" || path == "/index.html" {
        return (
            200,
            "OK",
            "Content-Type: text/html; charset=utf-8\r\nCache-Control: no-cache",
            EMBEDDED_UI_HTML.to_vec(),
        );
    }
    if let Some(raw_id) = path.strip_prefix("/cover/") {
        let decoded = percent_decode(raw_id);
        let id = decoded.strip_suffix(".webp").unwrap_or(&decoded);
        if let Some(bytes) = resolve_cover_webp(id) {
            let ct = match sniff_image_mime(&bytes) {
                "image/png" => "Content-Type: image/png\r\nCache-Control: public, max-age=3600",
                "image/jpeg" => "Content-Type: image/jpeg\r\nCache-Control: public, max-age=3600",
                "image/bmp" => "Content-Type: image/bmp\r\nCache-Control: public, max-age=3600",
                _ => "Content-Type: image/webp\r\nCache-Control: public, max-age=3600",
            };
            return (200, "OK", ct, bytes);
        }
    }
    (404, "Not Found", "Content-Type: text/plain", Vec::new())
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn fast_slice_layer_from_bytes(bytes: &[u8], target_idx: usize) -> Option<Vec<u8>> {
    let end = bytes
        .iter()
        .take(4096)
        .enumerate()
        .skip(4)
        .find(|(_, b)| **b == 10)?
        .0;
    let m: pack::Manifest = serde_json::from_slice(&bytes[4..end]).ok()?;
    let (rel, len) = m.layer_span(target_idx)?;
    let offset = end + 1 + rel;
    bytes.get(offset..offset + len).map(|s| s.to_vec())
}

fn fast_slice_layer_from_file(path: &std::path::Path, target_idx: usize) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let n = (file.metadata().ok()?.len().min(4096)) as usize;
    if n < 6 {
        return None;
    }
    let mut header = vec![0u8; n];
    file.read_exact(&mut header).ok()?;
    let end = header
        .iter()
        .enumerate()
        .skip(4)
        .find(|(_, b)| **b == 10)?
        .0;
    let m: pack::Manifest = serde_json::from_slice(&header[4..end]).ok()?;
    let (rel, len) = m.layer_span(target_idx)?;
    let offset = (end + 1 + rel) as u64;
    if len == 0 || len > 16 * 1024 * 1024 {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn sniff_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.starts_with(b"BM") {
        "image/bmp"
    } else {
        "image/webp"
    }
}

static COVER_CACHE: OnceLock<Mutex<HashMap<String, Vec<u8>>>> = OnceLock::new();

pub fn invalidate_cover(id: &str) {
    let lookup_id = if id.eq_ignore_ascii_case("mountain") {
        ""
    } else {
        id
    };
    if let Some(cache) = COVER_CACHE.get()
        && let Ok(mut guard) = cache.lock()
    {
        guard.remove(lookup_id);
    }
}

fn resolve_cover_webp(id: &str) -> Option<Vec<u8>> {
    let lookup_id = if id.eq_ignore_ascii_case("mountain") {
        ""
    } else {
        id
    };
    let cache = COVER_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(hit) = guard.get(lookup_id)
    {
        return Some(hit.clone());
    }

    let resolved = if !lookup_id.is_empty()
        && let Some(bytes) = catalog::cached_preview_bytes(lookup_id)
    {
        Some(bytes)
    } else if lookup_id.is_empty() {
        pack::builtin("").and_then(|b| fast_slice_layer_from_bytes(b.bytes, 2))
    } else if let Some(file_path) = model::find_scene_file(lookup_id) {
        fast_slice_layer_from_file(&file_path, 0)
    } else {
        pack::builtin(lookup_id).and_then(|b| fast_slice_layer_from_bytes(b.bytes, 0))
    };

    if let Some(bytes) = resolved {
        if let Ok(mut guard) = cache.lock() {
            guard.insert(lookup_id.to_owned(), bytes.clone());
        }
        return Some(bytes);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_covers_resolve_to_valid_webp() {
        for id in [
            "mountain",
            "lighthouse-coast",
            "alpine-meadow",
            "forbidden-city-corner-tower",
        ] {
            let bytes = resolve_cover_webp(id).expect(id);
            assert!(bytes.len() > 16, "{id} too small");
            assert_eq!(&bytes[0..4], b"RIFF", "{id} missing RIFF");
            assert_eq!(&bytes[8..12], b"WEBP", "{id} missing WEBP");
        }
    }
}
