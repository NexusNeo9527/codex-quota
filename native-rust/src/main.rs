#![windows_subsystem = "windows"]

mod slint_ui;

use serde_json::Value;
use std::{
    cmp::Reverse,
    env,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    mem::{size_of, zeroed},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    process::Command,
    net::{SocketAddr, TcpListener, TcpStream},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, CreateEllipticRgn, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
        DrawTextW, Ellipse, EndPaint, FillRect, GetMonitorInfoW, GetStockObject, InvalidateRect,
        LineTo, MonitorFromPoint, MoveToEx, SelectObject, SetBkMode, SetMapMode, SetTextColor,
        RestoreDC, SaveDC, SelectClipRgn, SetViewportExtEx, SetWindowExtEx, SetWindowRgn, RoundRect, HBRUSH, HDC, HFONT, HGDIOBJ,
        MM_ANISOTROPIC, MM_TEXT, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, PS_SOLID,
        TRANSPARENT,
    },
    Graphics::GdiPlus::{
        GdipCreateFromHDC, GdipDeleteGraphics, GdipDisposeImage, GdipDrawImageRectI,
        GdipLoadImageFromFile, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, GpGraphics,
        GpImage,
    },
    System::LibraryLoader::GetModuleHandleW,
    Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
        WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
        WINHTTP_FLAG_SECURE,
    },
    Security::Credentials::{CredFree, CredReadW, CRED_TYPE_GENERIC},
    UI::{
        HiDpi::{GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
            GetWindowLongPtrW, GetWindowRect, LoadCursorW, LoadIconW, PostQuitMessage, RegisterClassExW, SendMessageW,
            SetCursor, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos,
            ShowWindow, TranslateMessage, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW,
            GWLP_USERDATA, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION,
            HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
            IDC_ARROW, LWA_ALPHA, MINMAXINFO, MSG,
            SC_MINIMIZE, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_NOACTIVATE, SWP_NOZORDER,
            WM_CLOSE, WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_LBUTTONUP,
            WM_NCCALCSIZE, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_SIZE, WM_SYSCOMMAND,
            WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOPMOST, WS_POPUP,
            WS_THICKFRAME, HWND_NOTOPMOST, HWND_TOPMOST,
        },
    },
};

const WIDTH: i32 = 352;
const HEIGHT: i32 = 220;
const MIN_WIDTH: i32 = 280;
const MIN_HEIGHT: i32 = 190;
const TITLE_HEIGHT: i32 = 38;
const FOOTER_HEIGHT: i32 = 24;
const CORNER_RADIUS: i32 = 16;
const RESIZE_BORDER: i32 = 7;
const TIMER_ID: usize = 1;
const REFRESH_SECONDS: u64 = 15;
const MAX_FILES: usize = 30;
const MAX_TAIL_BYTES: u64 = 512_000;
const TIBO_REFRESH_SECONDS: i64 = 120;
const TIBO_HOST: &str = "x.com";
const TIBO_PATH: &str = "/thsottiaux";
const X_API_HOST: &str = "api.x.com";
const X_BEARER_CREDENTIAL: &str = "CodexQuotaNative/XBearer";
const CHROME_DEBUG_PORT: u16 = 9222;
const TIBO_PROFILE_URL: &str = "https://x.com/thsottiaux";
const EXTENSION_PORT: u16 = 9185;
static EXTENSION_REFRESH_TOKEN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
struct QuotaWindow {
    used_percent: f64,
    window_minutes: i64,
    resets_at: i64,
}

#[derive(Clone)]
struct Snapshot {
    captured_at: i64,
    plan_type: Option<String>,
    windows: Vec<QuotaWindow>,
    reached: bool,
}

#[derive(Clone)]
struct TiboPost {
    id: String,
    text: String,
    created_at: i64,
    media_path: Option<PathBuf>,
}

struct TiboFeed {
    posts: Vec<TiboPost>,
    avatar_path: Option<PathBuf>,
}

struct TiboState {
    expanded: bool,
    posts: Vec<TiboPost>,
    error: Option<String>,
    fetched_at: Option<i64>,
    receiver: Option<Receiver<Result<TiboFeed, String>>>,
    avatar_path: Option<PathBuf>,
    manual_refresh_at: Option<i64>,
}

impl TiboState {
    fn new() -> Self {
        let persisted = fetch_tibo_posts_extension().ok();
        Self {
            expanded: false,
            posts: persisted.as_ref().map(|feed| feed.posts.clone()).unwrap_or_default(),
            error: None,
            fetched_at: persisted.as_ref().map(|_| unix_now()),
            receiver: None,
            avatar_path: persisted.and_then(|feed| feed.avatar_path),
            manual_refresh_at: None,
        }
    }

    fn is_fetching(&self) -> bool {
        self.receiver.is_some()
    }

    fn refresh_due(&self) -> bool {
        self.manual_refresh_at.is_some_and(|time| unix_now() >= time)
            || self.fetched_at.is_none_or(|time| unix_now() - time >= TIBO_REFRESH_SECONDS)
    }

    fn queue_manual_refresh(&mut self) {
        // Leave a moment for the extension to reload the X profile and write its cache.
        self.manual_refresh_at = Some(unix_now() + 4);
    }

    fn request_refresh(&mut self) {
        if self.is_fetching() {
            return;
        }
        self.manual_refresh_at = None;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(fetch_tibo_posts());
        });
        self.receiver = Some(receiver);
    }

    fn poll(&mut self) -> bool {
        let Some(receiver) = self.receiver.as_ref() else { return false };
        match receiver.try_recv() {
            Ok(Ok(feed)) => {
                self.posts = feed.posts;
                self.avatar_path = feed.avatar_path;
                self.error = None;
                self.fetched_at = Some(unix_now());
                self.receiver = None;
                true
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.fetched_at = Some(unix_now());
                self.receiver = None;
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.error = Some("动态同步进程已中断".into());
                self.receiver = None;
                true
            }
        }
    }
}

struct AppState {
    snapshot: Option<Snapshot>,
    error: Option<String>,
    pinned: bool,
    elapsed_seconds: u64,
    user_resized: bool,
    files: Vec<PathBuf>,
    file_cache_at: SystemTime,
    tibo: TiboState,
}

impl AppState {
    fn new() -> Self {
        Self {
            snapshot: None,
            error: None,
            pinned: true,
            elapsed_seconds: REFRESH_SECONDS,
            user_resized: false,
            files: Vec::new(),
            file_cache_at: UNIX_EPOCH,
            tibo: TiboState::new(),
        }
    }

    fn refresh(&mut self) {
        match read_latest_quota(self) {
            Ok(snapshot) => {
                self.snapshot = Some(snapshot);
                self.error = None;
            }
            Err(message) => self.error = Some(message),
        }
        self.elapsed_seconds = 0;
    }

    fn quota_count(&self) -> usize {
        self.snapshot.as_ref().map_or(1, |snapshot| snapshot.windows.len().clamp(1, 2))
    }

    fn tibo_top(&self) -> i32 {
        164 + (self.quota_count() as i32 - 1) * 56
    }

    fn preferred_height(&self) -> i32 {
        let post_area = if self.tibo.expanded { 118 } else { 0 };
        self.tibo_top() + 32 + post_area + FOOTER_HEIGHT
    }
}

struct PaintResources {
    regular: HFONT,
    semibold: HFONT,
    large: HFONT,
    small: HFONT,
    post: HFONT,
}

impl PaintResources {
    unsafe fn new() -> Self {
        unsafe {
            Self {
                regular: font(13, 400),
                semibold: font(13, 600),
                large: font(23, 700),
                small: font(10, 400),
                post: font(11, 400),
            }
        }
    }
}

impl Drop for PaintResources {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.regular as HGDIOBJ);
            DeleteObject(self.semibold as HGDIOBJ);
            DeleteObject(self.large as HGDIOBJ);
            DeleteObject(self.small as HGDIOBJ);
            DeleteObject(self.post as HGDIOBJ);
        }
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | ((g as u32) << 8) | ((b as u32) << 16)
}

unsafe fn font(size: i32, weight: i32) -> HFONT {
    let face = wide("Segoe UI");
    unsafe {
        CreateFontW(
            -size, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr(),
        )
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn dpi_scale(value: i32, dpi: u32) -> i32 {
    ((value as i64 * dpi as i64 + 48) / 96) as i32
}

fn dpi_unscale(value: i32, dpi: u32) -> i32 {
    ((value as i64 * 96 + dpi as i64 / 2) / dpi.max(1) as i64) as i32
}

fn parse_timestamp(value: &str) -> i64 {
    let bytes = value.as_bytes();
    if bytes.len() < 19 {
        return unix_now();
    }
    let number = |start: usize, len: usize| -> i64 {
        value.get(start..start + len).and_then(|v| v.parse().ok()).unwrap_or(0)
    };
    let year = number(0, 4);
    let month = number(5, 2);
    let day = number(8, 2);
    let hour = number(11, 2);
    let minute = number(14, 2);
    let second = number(17, 2);
    let mut epoch = days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    if let Some(pos) = value.get(19..).and_then(|tail| tail.find(['+', '-'])) {
        let absolute = 19 + pos;
        let sign = if bytes.get(absolute) == Some(&b'+') { 1 } else { -1 };
        let tz_hour = value.get(absolute + 1..absolute + 3).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        let tz_minute = value.get(absolute + 4..absolute + 6).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        epoch -= sign * (tz_hour * 3_600 + tz_minute * 60);
    }
    epoch
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * adjusted_month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn post_age(timestamp: i64) -> String {
    let age = (unix_now() - timestamp).max(0);
    match age {
        0..=59 => "刚刚".into(),
        60..=3_599 => format!("{}分钟前", age / 60),
        3_600..=86_399 => format!("{}小时前", age / 3_600),
        86_400..=604_799 => format!("{}天前", age / 86_400),
        _ => format!("{}天前", age / 86_400),
    }
}

fn tweet_timestamp(id: &str) -> Option<i64> {
    // X post IDs are Snowflakes: their upper bits encode milliseconds since 2010-11-04.
    let snowflake = id.parse::<u64>().ok()?;
    Some(((snowflake >> 22) + 1_288_834_974_657) as i64 / 1_000)
}

fn winhttp_get_bytes(host: &str, path: &str) -> Result<Vec<u8>, String> {
    unsafe {
        let agent = wide("CodexQuotaNative/2.0");
        let host_name = wide(host);
        let resource = wide(path);
        let verb = wide("GET");
        let session = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            null(),
            null(),
            0,
        );
        if session.is_null() {
            return Err("无法初始化网络请求".into());
        }
        let connect = WinHttpConnect(session, host_name.as_ptr(), 443, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return Err("无法连接 X 时间线".into());
        }
        let request = WinHttpOpenRequest(
            connect,
            verb.as_ptr(),
            resource.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("无法创建时间线请求".into());
        }
        let sent = WinHttpSendRequest(request, null(), 0, null(), 0, 0, 0) != 0;
        let received = sent && WinHttpReceiveResponse(request, null_mut()) != 0;
        if !received {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err("X 时间线请求未成功".into());
        }

        let mut bytes = Vec::new();
        loop {
            let mut available = 0u32;
            if WinHttpQueryDataAvailable(request, &mut available) == 0 {
                break;
            }
            if available == 0 {
                break;
            }
            if bytes.len() + available as usize > 1_500_000 {
                WinHttpCloseHandle(request);
                WinHttpCloseHandle(connect);
                WinHttpCloseHandle(session);
                return Err("X 时间线响应过大".into());
            }
            let start = bytes.len();
            bytes.resize(start + available as usize, 0);
            let mut read = 0u32;
            if WinHttpReadData(
                request,
                bytes[start..].as_mut_ptr().cast(),
                available,
                &mut read,
            ) == 0 {
                break;
            }
            bytes.truncate(start + read as usize);
        }
        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        Ok(bytes)
    }
}

fn winhttp_get(host: &str, path: &str) -> Result<String, String> {
    String::from_utf8(winhttp_get_bytes(host, path)?)
        .map_err(|_| "X 时间线返回了无法读取的内容".into())
}

fn x_bearer_token() -> Option<String> {
    if let Ok(token) = env::var("X_BEARER_TOKEN") {
        if !token.trim().is_empty() {
            return Some(token);
        }
    }
    unsafe {
        let target = wide(X_BEARER_CREDENTIAL);
        let mut credential = null_mut();
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) == 0 || credential.is_null() {
            return None;
        }
        let data = std::slice::from_raw_parts((*credential).CredentialBlob, (*credential).CredentialBlobSize as usize);
        let token = String::from_utf8(data.to_vec()).ok().filter(|value| !value.trim().is_empty());
        CredFree(credential.cast());
        token
    }
}

fn winhttp_get_authorized(host: &str, path: &str, bearer: &str) -> Result<String, String> {
    unsafe {
        let agent = wide("CodexQuotaNative/2.0");
        let host_name = wide(host);
        let resource = wide(path);
        let verb = wide("GET");
        let headers = wide(&format!("Authorization: Bearer {bearer}\r\n"));
        let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0);
        if session.is_null() { return Err("无法初始化 X API 请求".into()); }
        let connect = WinHttpConnect(session, host_name.as_ptr(), 443, 0);
        if connect.is_null() { WinHttpCloseHandle(session); return Err("无法连接 X API".into()); }
        let request = WinHttpOpenRequest(connect, verb.as_ptr(), resource.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE);
        if request.is_null() { WinHttpCloseHandle(connect); WinHttpCloseHandle(session); return Err("无法创建 X API 请求".into()); }
        let sent = WinHttpSendRequest(request, headers.as_ptr(), u32::MAX, null(), 0, 0, 0) != 0;
        let received = sent && WinHttpReceiveResponse(request, null_mut()) != 0;
        if !received { WinHttpCloseHandle(request); WinHttpCloseHandle(connect); WinHttpCloseHandle(session); return Err("X API 请求未成功，请检查 Bearer Token".into()); }
        let mut bytes = Vec::new();
        loop {
            let mut available = 0u32;
            if WinHttpQueryDataAvailable(request, &mut available) == 0 || available == 0 { break; }
            let start = bytes.len();
            bytes.resize(start + available as usize, 0);
            let mut read = 0u32;
            if WinHttpReadData(request, bytes[start..].as_mut_ptr().cast(), available, &mut read) == 0 { break; }
            bytes.truncate(start + read as usize);
        }
        WinHttpCloseHandle(request); WinHttpCloseHandle(connect); WinHttpCloseHandle(session);
        String::from_utf8(bytes).map_err(|_| "X API 返回了无法读取的内容".into())
    }
}

fn html_unescape(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn meta_value(section: &str, property: &str) -> Option<String> {
    let property_marker = format!(r#"itemProp="{property}""#);
    let marker_at = section.find(&property_marker)?;
    let before = &section[..marker_at];
    let content_at = before.rfind(r#"content=""#)? + "content=\"".len();
    let content = &before[content_at..];
    Some(html_unescape(content.get(..content.find('"')?)?))
}

fn profile_image_url(page: &str) -> Option<String> {
    let marker = "https://pbs.twimg.com/profile_images/";
    let start = page.find(marker)?;
    let value = &page[start..];
    let end = value.find('"')?;
    Some(html_unescape(&value[..end]))
}

fn cache_tibo_avatar(url: &str) -> Option<PathBuf> {
    let address = url.strip_prefix("https://")?;
    let (host, path_tail) = address.split_once('/')?;
    if host != "pbs.twimg.com" || !path_tail.starts_with("profile_images/") {
        return None;
    }
    let bytes = winhttp_get_bytes(host, &format!("/{path_tail}")).ok()?;
    if bytes.len() < 512 || bytes.len() > 2_000_000 {
        return None;
    }
    let cache_root = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)?
        .join("CodexQuotaNative");
    fs::create_dir_all(&cache_root).ok()?;
    let destination = cache_root.join("tibo-avatar.jpg");
    fs::write(&destination, bytes).ok()?;
    Some(destination)
}

fn cache_tibo_media(post_id: &str, url: &str) -> Option<PathBuf> {
    let address = url.strip_prefix("https://")?;
    let (host, path_tail) = address.split_once('/')?;
    let bytes = winhttp_get_bytes(host, &format!("/{path_tail}")).ok()?;
    if bytes.len() < 512 || bytes.len() > 12_000_000 { return None; }
    let cache_root = env::var_os("LOCALAPPDATA").map(PathBuf::from)?.join("CodexQuotaNative");
    fs::create_dir_all(&cache_root).ok()?;
    let destination = cache_root.join(format!("tibo-media-{post_id}.jpg"));
    fs::write(&destination, bytes).ok()?;
    Some(destination)
}

fn fetch_tibo_posts_api(bearer: &str) -> Result<TiboFeed, String> {
    let user = winhttp_get_authorized(X_API_HOST, "/2/users/by/username/thsottiaux?user.fields=profile_image_url", bearer)?;
    if user.contains("credits depleted") {
        return Err("X API 余额不足，请在 console.x.com 购买 API credits 后重试".into());
    }
    let user: Value = serde_json::from_str(&user).map_err(|_| "无法解析 X 用户资料".to_string())?;
    let user_data = user.get("data").ok_or_else(|| "X API 未返回用户资料".to_string())?;
    let user_id = user_data.get("id").and_then(Value::as_str).ok_or_else(|| "X API 未返回用户 ID".to_string())?;
    let path = format!("/2/users/{user_id}/tweets?max_results=1&tweet.fields=created_at");
    let timeline = winhttp_get_authorized(X_API_HOST, &path, bearer)?;
    if timeline.contains("credits depleted") {
        return Err("X API 余额不足，请在 console.x.com 购买 API credits 后重试".into());
    }
    let timeline: Value = serde_json::from_str(&timeline).map_err(|_| "无法解析 X 最新时间线".to_string())?;
    let post = timeline.pointer("/data/0").ok_or_else(|| "该账号暂时没有可显示的最新帖子".to_string())?;
    let id = post.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
    let text = post.get("text").and_then(Value::as_str).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    if id.is_empty() || text.is_empty() { return Err("X API 返回的最新帖子不完整".into()); }
    let created_at = post.get("created_at").and_then(Value::as_str).map(parse_timestamp).unwrap_or_else(|| tweet_timestamp(&id).unwrap_or(0));
    let avatar_path = user_data.get("profile_image_url").and_then(Value::as_str).and_then(cache_tibo_avatar);
    Ok(TiboFeed { posts: vec![TiboPost { id, text, created_at, media_path: None }], avatar_path })
}

fn chrome_debug_json(path: &str) -> Result<Value, String> {
    let address = SocketAddr::from(([127, 0, 0, 1], CHROME_DEBUG_PORT));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))
        .map_err(|_| "X 浏览器未连接".to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok();
    stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").as_bytes())
        .map_err(|_| "无法读取 X 浏览器".to_string())?;
    let mut response = String::new();
    stream.read_to_string(&mut response).map_err(|_| "X 浏览器没有返回数据".to_string())?;
    let body = response.split_once("\r\n\r\n").map(|(_, value)| value).ok_or_else(|| "X 浏览器返回格式异常".to_string())?;
    serde_json::from_str(body).map_err(|_| "无法解析 X 浏览器数据".to_string())
}

fn extension_cache_path() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA").map(PathBuf::from).map(|path| path.join("CodexQuotaNative\\tibo-extension.json"))
}

fn window_position_path() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA").map(PathBuf::from).map(|path| path.join("CodexQuotaNative\\window-position.json"))
}

pub(crate) fn read_window_position() -> Option<(i32, i32)> {
    let value: Value = serde_json::from_str(&fs::read_to_string(window_position_path()?).ok()?).ok()?;
    if value.get("version")?.as_i64() != Some(2) { return None; }
    let x = value.get("x")?.as_i64()? as i32;
    let y = value.get("y")?.as_i64()? as i32;
    ((-32_000..=32_000).contains(&x) && (-32_000..=32_000).contains(&y)).then_some((x, y))
}

pub(crate) fn save_window_position(x: i32, y: i32) {
    let Some(path) = window_position_path() else { return };
    if fs::create_dir_all(path.parent().unwrap_or_else(|| Path::new("."))).is_ok() {
        let _ = fs::write(path, serde_json::json!({ "version": 2, "x": x, "y": y }).to_string());
    }
}

fn cached_tibo_avatar() -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os("LOCALAPPDATA")?).join("CodexQuotaNative\\tibo-avatar.jpg");
    path.is_file().then_some(path)
}

fn fetch_tibo_posts_extension() -> Result<TiboFeed, String> {
    let cache = extension_cache_path().ok_or_else(|| "无法访问本机扩展缓存".to_string())?;
    let _ = fs::metadata(&cache).map_err(|_| "Chrome 扩展尚未同步帖子".to_string())?;
    let payload: Value = serde_json::from_str(&fs::read_to_string(&cache).map_err(|_| "无法读取 Chrome 扩展数据".to_string())?).map_err(|_| "Chrome 扩展数据格式异常".to_string())?;
    let source = payload.get("posts").and_then(Value::as_array).cloned().unwrap_or_else(|| vec![payload.clone()]);
    let posts = source.into_iter().take(3).filter_map(|post| {
        let id = post.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        let text = post.get("text").and_then(Value::as_str).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        (!id.is_empty() && !text.is_empty()).then(|| TiboPost {
            created_at: post.get("created_at").and_then(Value::as_str).map(parse_timestamp).unwrap_or_else(|| tweet_timestamp(&id).unwrap_or(0)),
            media_path: post.get("media").and_then(Value::as_str).and_then(|url| cache_tibo_media(&id, url)),
            id,
            text,
        })
    }).collect::<Vec<_>>();
    if posts.is_empty() { return Err("Chrome 扩展返回的最新帖子不完整".into()); }
    let avatar_path = payload.get("avatar").and_then(Value::as_str).and_then(cache_tibo_avatar).or_else(cached_tibo_avatar);
    Ok(TiboFeed { posts, avatar_path })
}

fn handle_extension_connection(mut stream: TcpStream) {
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok();
    let mut request = Vec::new();
    let _ = stream.read_to_end(&mut request);
    let request = String::from_utf8_lossy(&request);
    if request.starts_with("GET /tibo-refresh HTTP/") {
        let token = EXTENSION_REFRESH_TOKEN.load(Ordering::Relaxed);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{token}"
        );
        let _ = stream.write_all(response.as_bytes());
        return;
    }

    let valid_path = request.starts_with("POST /tibo HTTP/");
    let body = request.split_once("\r\n\r\n").map(|(_, body)| body).unwrap_or_default();
    let valid_post = serde_json::from_str::<Value>(body).ok().filter(|payload| {
        let posts = payload.get("posts").and_then(Value::as_array);
        posts.is_some_and(|posts| !posts.is_empty() && posts.len() <= 3 && posts.iter().all(|post|
            post.get("id").and_then(Value::as_str).is_some_and(|id| id.chars().all(|character| character.is_ascii_digit()))
                && post.get("text").and_then(Value::as_str).is_some_and(|text| !text.is_empty() && text.len() <= 8_000)
        ))
    });
    let accepted = valid_path && valid_post.is_some_and(|post| extension_cache_path().is_some_and(|path| {
        fs::create_dir_all(path.parent().unwrap_or_else(|| Path::new("."))).is_ok() && fs::write(path, post.to_string()).is_ok()
    }));
    let response = if accepted { "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n" } else { "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n" };
    let _ = stream.write_all(response.as_bytes());
}

pub(crate) fn request_extension_refresh() {
    EXTENSION_REFRESH_TOKEN.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn start_extension_listener() {
    thread::spawn(|| {
        let Ok(listener) = TcpListener::bind(("127.0.0.1", EXTENSION_PORT)) else { return };
        for stream in listener.incoming().flatten() {
            thread::spawn(|| handle_extension_connection(stream));
        }
    });
}

fn fetch_tibo_posts_browser() -> Result<TiboFeed, String> {
    let targets = chrome_debug_json("/json/list")?;
    let websocket = targets.as_array()
        .and_then(|targets| targets.iter().find(|target| target.get("type").and_then(Value::as_str) == Some("page") && target.get("url").and_then(Value::as_str).is_some_and(|url| url.starts_with(TIBO_PROFILE_URL))))
        .and_then(|target| target.get("webSocketDebuggerUrl").and_then(Value::as_str))
        .ok_or_else(|| "请先点击“启动 X 同步”，并在打开的窗口登录 X".to_string())?;
    let (mut socket, _) = tungstenite::connect(websocket).map_err(|_| "无法连接 X 浏览器页面".to_string())?;
    let expression = r#"JSON.stringify(Array.from(document.querySelectorAll('article')).map(article => { const time = article.querySelector('time'); const own = article.querySelector('a[href=\"/thsottiaux\"]'); return { id: (time && time.parentElement && time.parentElement.getAttribute('href') || '').split('/status/')[1] || '', text: article.innerText || '', created_at: time && time.getAttribute('datetime') || '', avatar: article.querySelector('img[src*=\"profile_images\"]')?.src || '', own: !!own }; }).filter(post => post.own && post.id && post.text))"#;
    socket.send(tungstenite::Message::text(serde_json::json!({"id": 1, "method": "Runtime.evaluate", "params": {"expression": expression, "returnByValue": true}}).to_string()))
        .map_err(|_| "无法向 X 浏览器读取帖子".to_string())?;
    loop {
        let message = socket.read().map_err(|_| "X 浏览器未返回帖子".to_string())?;
        if !message.is_text() { continue; }
        let reply: Value = serde_json::from_str(message.to_text().map_err(|_| "X 浏览器数据异常".to_string())?).map_err(|_| "X 浏览器数据异常".to_string())?;
        if reply.get("id").and_then(Value::as_i64) != Some(1) { continue; }
        let raw_posts = reply.pointer("/result/result/value").and_then(Value::as_str).ok_or_else(|| "X 页面尚未加载帖子".to_string())?;
        let posts: Value = serde_json::from_str(raw_posts).map_err(|_| "无法解析 X 页面帖子".to_string())?;
        let post = posts.as_array().and_then(|posts| posts.first()).ok_or_else(|| "X 页面暂时没有可显示的帖子".to_string())?;
        let id = post.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        let text = post.get("text").and_then(Value::as_str).unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        if id.is_empty() || text.is_empty() { return Err("X 页面返回的最新帖子不完整".into()); }
        let created_at = post.get("created_at").and_then(Value::as_str).map(parse_timestamp).unwrap_or_else(|| tweet_timestamp(&id).unwrap_or(0));
        let avatar_path = post.get("avatar").and_then(Value::as_str).and_then(cache_tibo_avatar);
        return Ok(TiboFeed { posts: vec![TiboPost { id, text, created_at, media_path: None }], avatar_path });
    }
}

fn extension_directory() -> PathBuf {
    env::current_exe().ok()
        .and_then(|path| path.parent().map(|parent| parent.join("chrome-extension")))
        .filter(|path| path.join("manifest.json").is_file())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("chrome-extension"))
}

pub(crate) fn open_extension_folder() -> Result<(), String> {
    let directory = extension_directory();
    if !directory.join("manifest.json").is_file() { return Err("扩展文件未找到，请重新安装新版软件".into()); }
    Command::new("explorer.exe").arg(directory).spawn().map_err(|_| "无法打开扩展文件夹".to_string())?;
    Ok(())
}

fn fetch_tibo_posts() -> Result<TiboFeed, String> {
    if let Ok(feed) = fetch_tibo_posts_extension() {
        return Ok(feed);
    }
    if let Ok(feed) = fetch_tibo_posts_browser() {
        return Ok(feed);
    }
    if let Some(bearer) = x_bearer_token() {
        return fetch_tibo_posts_api(&bearer);
    }
    let page = winhttp_get(TIBO_HOST, TIBO_PATH)?;
    let mut posts = Vec::new();
    let mut remainder = page.as_str();
    while let Some(id_marker) = remainder.find(r#"data-tweet-id=""#) {
        let after_id_marker = &remainder[id_marker + "data-tweet-id=\"".len()..];
        let Some(id_end) = after_id_marker.find('"') else { break };
        let id = &after_id_marker[..id_end];
        let after_id = &after_id_marker[id_end..];
        let next_marker = after_id.find(r#"data-tweet-id=""#).unwrap_or(after_id.len());
        let section = &after_id[..next_marker];
        let text = meta_value(section, "articleBody").unwrap_or_default();
        let created_at = meta_value(section, "datePublished")
            .as_deref()
            .map(parse_timestamp)
            .unwrap_or(0)
            .max(tweet_timestamp(id).unwrap_or(0));
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !id.is_empty() && !text.is_empty() {
            posts.push(TiboPost { id: id.to_owned(), text, created_at, media_path: None });
        }
        remainder = &after_id[next_marker..];
    }
    posts.sort_by_key(|post| Reverse(post.created_at));
    posts.dedup_by(|a, b| a.id == b.id);
    posts.truncate(1);
    if posts.is_empty() {
        return Err("X 官方资料页暂时没有可显示的帖子".into());
    }
    let avatar_path = profile_image_url(&page).and_then(|url| cache_tibo_avatar(&url));
    Ok(TiboFeed { posts, avatar_path })
}

fn collect_session_files(directory: &Path, result: &mut Vec<(SystemTime, PathBuf)>) {
    let Ok(entries) = fs::read_dir(directory) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_session_files(&path, result);
        } else if path.extension().and_then(|v| v.to_str()) == Some("jsonl") {
            if let Ok(metadata) = entry.metadata() {
                result.push((metadata.modified().unwrap_or(UNIX_EPOCH), path));
            }
        }
    }
}

fn recent_files(state: &mut AppState) -> Vec<PathBuf> {
    if state.file_cache_at.elapsed().unwrap_or(Duration::MAX) < Duration::from_secs(60) {
        return state.files.clone();
    }
    let home = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(|v| PathBuf::from(v).join(".codex")))
        .unwrap_or_else(|| PathBuf::from(".codex"));
    let mut found = Vec::new();
    collect_session_files(&home.join("sessions"), &mut found);
    found.sort_by_key(|(modified, _)| Reverse(*modified));
    state.files = found.into_iter().take(MAX_FILES).map(|(_, path)| path).collect();
    state.file_cache_at = SystemTime::now();
    state.files.clone()
}

fn read_tail(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let length = size.min(MAX_TAIL_BYTES);
    file.seek(SeekFrom::Start(size - length))?;
    let mut bytes = Vec::with_capacity(length as usize);
    file.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_latest_quota(state: &mut AppState) -> Result<Snapshot, String> {
    let mut latest: Option<Snapshot> = None;
    for path in recent_files(state) {
        let Ok(content) = read_tail(&path) else { continue };
        for line in content.lines().rev() {
            if !line.contains("\"rate_limits\"") {
                continue;
            }
            let Ok(record) = serde_json::from_str::<Value>(line) else { continue };
            let Some(limits) = record.pointer("/payload/rate_limits") else { continue };
            let mut windows = Vec::new();
            for key in ["primary", "secondary"] {
                let Some(window) = limits.get(key).filter(|v| !v.is_null()) else { continue };
                windows.push(QuotaWindow {
                    used_percent: window.get("used_percent").and_then(Value::as_f64).unwrap_or(0.0),
                    window_minutes: window.get("window_minutes").and_then(Value::as_i64).unwrap_or(0),
                    resets_at: window.get("resets_at").and_then(Value::as_i64).unwrap_or(0),
                });
            }
            if windows.is_empty() {
                continue;
            }
            let snapshot = Snapshot {
                captured_at: record.get("timestamp").and_then(Value::as_str).map(parse_timestamp).unwrap_or_else(unix_now),
                plan_type: limits.get("plan_type").and_then(Value::as_str).map(str::to_owned),
                reached: limits.get("rate_limit_reached_type").is_some_and(|v| !v.is_null()),
                windows,
            };
            if latest.as_ref().is_none_or(|current| snapshot.captured_at > current.captured_at) {
                latest = Some(snapshot);
            }
        }
    }
    latest.ok_or_else(|| "还没有找到 Codex 额度快照，请先在 Codex 中发送一条消息。".into())
}

fn quota_label(minutes: i64) -> String {
    match minutes {
        300 => "5 小时额度".into(),
        10_080 => "7 天额度".into(),
        value if value >= 1_440 && value % 1_440 == 0 => format!("{} 天额度", value / 1_440),
        value if value >= 60 && value % 60 == 0 => format!("{} 小时额度", value / 60),
        value => format!("{value} 分钟额度"),
    }
}

fn countdown(resets_at: i64) -> String {
    let remaining = (resets_at - unix_now()).max(0);
    if remaining == 0 {
        return "即将重置".into();
    }
    let days = remaining / 86_400;
    let hours = remaining % 86_400 / 3_600;
    let minutes = remaining % 3_600 / 60;
    if days > 0 {
        format!("{days}天 {hours}小时后重置")
    } else if hours > 0 {
        format!("{hours}小时 {minutes}分后重置")
    } else {
        format!("{}分钟后重置", minutes.max(1))
    }
}

fn freshness(captured_at: i64) -> String {
    let age = (unix_now() - captured_at).max(0);
    match age {
        0..=9 => "刚刚更新".into(),
        10..=59 => format!("{age}秒前更新"),
        60..=3_599 => format!("{}分钟前更新", age / 60),
        _ => format!("{}小时前更新", age / 3_600),
    }
}

unsafe fn fill(hdc: HDC, rect: RECT, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(hdc, &rect, brush);
        DeleteObject(brush as HGDIOBJ);
    }
}

unsafe fn fill_round(hdc: HDC, rect: RECT, radius: i32, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        let old_brush = SelectObject(hdc, brush as HGDIOBJ);
        let null_pen = GetStockObject(8);
        let old_pen = SelectObject(hdc, null_pen);
        RoundRect(hdc, rect.left, rect.top, rect.right, rect.bottom, radius, radius);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        DeleteObject(brush as HGDIOBJ);
    }
}

unsafe fn text(hdc: HDC, value: &str, mut rect: RECT, color: COLORREF, font: HFONT, flags: u32) {
    let value = wide(value);
    unsafe {
        SelectObject(hdc, font as HGDIOBJ);
        SetTextColor(hdc, color);
        SetBkMode(hdc, TRANSPARENT as i32);
        DrawTextW(hdc, value.as_ptr(), -1, &mut rect, flags);
    }
}

unsafe fn line(hdc: HDC, x1: i32, y1: i32, x2: i32, y2: i32, color: COLORREF, width: i32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width, color);
        let old = SelectObject(hdc, pen as HGDIOBJ);
        MoveToEx(hdc, x1, y1, null_mut());
        LineTo(hdc, x2, y2);
        SelectObject(hdc, old);
        DeleteObject(pen as HGDIOBJ);
    }
}

unsafe fn paint(hwnd: HWND, state: &AppState) {
    unsafe {
        let mut ps: PAINTSTRUCT = zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut client: RECT = zeroed();
        GetClientRect(hwnd, &mut client);
        let dpi = GetDpiForWindow(hwnd).max(96);
        SetMapMode(hdc, MM_ANISOTROPIC);
        SetWindowExtEx(hdc, 96, 96, null_mut());
        SetViewportExtEx(hdc, dpi as i32, dpi as i32, null_mut());
        let w = dpi_unscale(client.right, dpi);
        let h = dpi_unscale(client.bottom, dpi);
        client.right = w;
        client.bottom = h;
        let fonts = PaintResources::new();

        fill(hdc, client, rgb(23, 26, 29));
        fill(hdc, RECT { left: 0, top: 0, right: w, bottom: TITLE_HEIGHT }, rgb(17, 20, 22));
        fill(hdc, RECT { left: 0, top: TITLE_HEIGHT, right: w, bottom: 96 }, rgb(31, 35, 38));
        fill(hdc, RECT { left: 0, top: h - FOOTER_HEIGHT, right: w, bottom: h }, rgb(17, 20, 22));
        line(hdc, 0, TITLE_HEIGHT - 1, w, TITLE_HEIGHT - 1, rgb(47, 51, 54), 1);
        line(hdc, 0, h - FOOTER_HEIGHT, w, h - FOOTER_HEIGHT, rgb(47, 51, 54), 1);

        let dot_brush = CreateSolidBrush(if state.error.is_some() { rgb(255, 138, 138) } else { rgb(142, 231, 178) });
        let old_brush = SelectObject(hdc, dot_brush as HGDIOBJ);
        let stock_pen = GetStockObject(8);
        let old_pen = SelectObject(hdc, stock_pen);
        Ellipse(hdc, 14, 16, 22, 24);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        DeleteObject(dot_brush as HGDIOBJ);

        text(hdc, "Codex 额度", RECT { left: 29, top: 10, right: 112, bottom: 33 }, rgb(244, 246, 247), fonts.semibold, 0x20);
        if let Some(plan) = state.snapshot.as_ref().and_then(|v| v.plan_type.as_ref()) {
            let label = plan.chars().next().map(|c| c.to_uppercase().collect::<String>() + &plan[c.len_utf8()..]).unwrap_or_default();
            fill_round(hdc, RECT { left: 114, top: 10, right: 156, bottom: 30 }, 4, rgb(40, 45, 49));
            text(hdc, &label, RECT { left: 119, top: 12, right: 153, bottom: 28 }, rgb(184, 193, 199), fonts.small, 0x20);
        }

        draw_actions(hdc, w, state.pinned);

        let first = state.snapshot.as_ref().and_then(|s| s.windows.first());
        let available = first.map(|q| (100.0 - q.used_percent).round().clamp(0.0, 100.0) as i32);
        let activity = rgb(190, 198, 203);
        line(hdc, 14, 69, 18, 69, activity, 1);
        line(hdc, 18, 69, 20, 63, activity, 1);
        line(hdc, 20, 63, 23, 75, activity, 1);
        line(hdc, 23, 75, 26, 66, activity, 1);
        line(hdc, 26, 66, 29, 69, activity, 1);
        line(hdc, 29, 69, 33, 69, activity, 1);
        text(hdc, "当前可用", RECT { left: 38, top: 57, right: 104, bottom: 82 }, activity, fonts.regular, 0x20);
        text(hdc, &available.map(|v| format!("{v}%")).unwrap_or_else(|| "--".into()), RECT { left: 105, top: 51, right: 180, bottom: 86 }, rgb(142, 231, 178), fonts.large, 0x20);
        let fresh = state.snapshot.as_ref().map(|s| freshness(s.captured_at)).unwrap_or_else(|| "正在连接 Codex".into());
        text(hdc, &fresh, RECT { left: w - 130, top: 59, right: w - 14, bottom: 81 }, rgb(170, 178, 184), fonts.small, 0x22);

        let windows = state.snapshot.as_ref().map(|s| s.windows.as_slice()).unwrap_or(&[]);
        let content_top = 105;
        if windows.is_empty() {
            draw_meter(hdc, &fonts, 0, None, content_top, w);
        } else {
            let gap = 8;
            let meter_height = 48;
            for (index, quota) in windows.iter().take(2).enumerate() {
                draw_meter(hdc, &fonts, index, Some(quota), content_top + index as i32 * (meter_height + gap), w);
            }
        }

        draw_tibo_panel(hdc, &fonts, state, w, h, dpi);

        let status = state.error.as_deref().unwrap_or_else(|| {
            if state.snapshot.as_ref().is_some_and(|s| s.reached) { "当前额度已达到限制" } else { "每 15 秒自动同步" }
        });
        let status_color = if state.error.is_some() { rgb(255, 170, 170) } else { rgb(137, 147, 154) };
        text(hdc, status, RECT { left: 14, top: h - 19, right: w - 14, bottom: h - 3 }, status_color, fonts.small, 0x20 | 0x8000);

        EndPaint(hwnd, &ps);
    }
}

unsafe fn draw_tibo_panel(hdc: HDC, fonts: &PaintResources, state: &AppState, width: i32, height: i32, dpi: u32) {
    unsafe {
        let top = state.tibo_top();
        let footer_top = height - FOOTER_HEIGHT;
        fill_round(
            hdc,
            RECT { left: 10, top, right: width - 10, bottom: top + 29 },
            7,
            rgb(31, 36, 40),
        );
        let icon_color = rgb(142, 231, 178);
        line(hdc, 18, top + 8, 28, top + 21, icon_color, 2);
        line(hdc, 28, top + 8, 18, top + 21, icon_color, 2);
        text(
            hdc,
            "Tibo 动态",
            RECT { left: 38, top: top + 5, right: 105, bottom: top + 25 },
            rgb(238, 241, 242),
            fonts.semibold,
            0x20,
        );
        text(
            hdc,
            "@thsottiaux",
            RECT { left: 108, top: top + 7, right: width - 76, bottom: top + 24 },
            rgb(137, 147, 154),
            fonts.small,
            0x20,
        );
        let cue = if state.tibo.expanded { "收起" } else { "展开" };
        text(
            hdc,
            cue,
            RECT { left: width - 60, top: top + 6, right: width - 28, bottom: top + 24 },
            rgb(170, 178, 184),
            fonts.small,
            0x22,
        );
        let arrow_x = width - 21;
        if state.tibo.expanded {
            line(hdc, arrow_x - 4, top + 18, arrow_x, top + 13, rgb(170, 178, 184), 1);
            line(hdc, arrow_x, top + 13, arrow_x + 4, top + 18, rgb(170, 178, 184), 1);
        } else {
            line(hdc, arrow_x - 4, top + 12, arrow_x, top + 17, rgb(170, 178, 184), 1);
            line(hdc, arrow_x, top + 17, arrow_x + 4, top + 12, rgb(170, 178, 184), 1);
        }

        if !state.tibo.expanded {
            return;
        }

        fill(hdc, RECT { left: 10, top: top + 34, right: width - 10, bottom: footer_top - 8 }, rgb(27, 31, 34));
        if state.tibo.is_fetching() {
            text(
                hdc,
                "正在同步 X 官方资料页…",
                RECT { left: 20, top: top + 50, right: width - 20, bottom: top + 74 },
                rgb(170, 178, 184),
                fonts.regular,
                0x20,
            );
        } else if let Some(error) = state.tibo.error.as_deref() {
            text(
                hdc,
                error,
                RECT { left: 20, top: top + 50, right: width - 20, bottom: top + 88 },
                rgb(255, 170, 170),
                fonts.small,
                0x10 | 0x8000,
            );
        } else if state.tibo.posts.is_empty() {
            text(
                hdc,
                "展开后会自动同步 Tibo 的最新帖子。",
                RECT { left: 20, top: top + 50, right: width - 20, bottom: top + 74 },
                rgb(170, 178, 184),
                fonts.small,
                0x20,
            );
        } else {
            for (index, post) in state.tibo.posts.iter().enumerate() {
                let card_top = top + 39 + index as i32 * 110;
                fill_round(
                    hdc,
                    RECT { left: 16, top: card_top, right: width - 16, bottom: card_top + 104 },
                    6,
                    rgb(35, 40, 44),
                );
                draw_tibo_avatar(hdc, state.tibo.avatar_path.as_deref(), 25, card_top + 8, 28, dpi);
                let age = post_age(post.created_at);
                text(
                    hdc,
                    &format!("Tibo  ·  {age}"),
                    RECT { left: 62, top: card_top + 11, right: width - 25, bottom: card_top + 28 },
                    rgb(142, 231, 178),
                    fonts.small,
                    0x20,
                );
                text(
                    hdc,
                    &post.text,
                    RECT { left: 25, top: card_top + 43, right: width - 25, bottom: card_top + 96 },
                    rgb(220, 225, 228),
                    fonts.post,
                    0x10 | 0x8000,
                );
            }
        }
    }
}

unsafe fn draw_tibo_avatar(hdc: HDC, path: Option<&Path>, x: i32, y: i32, size: i32, dpi: u32) {
    unsafe {
        let border = CreateSolidBrush(rgb(142, 231, 178));
        let old_brush = SelectObject(hdc, border as HGDIOBJ);
        let null_pen = GetStockObject(8);
        let old_pen = SelectObject(hdc, null_pen);
        Ellipse(hdc, x - 1, y - 1, x + size + 1, y + size + 1);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        DeleteObject(border as HGDIOBJ);

        let Some(path) = path else {
            return;
        };
        let filename = wide(&path.to_string_lossy());
        let mut image: *mut GpImage = null_mut();
        if GdipLoadImageFromFile(filename.as_ptr(), &mut image) != 0 || image.is_null() {
            return;
        }
        // Keep GDI+'s pixel coordinates independent from the logical mapping used by the window.
        let saved = SaveDC(hdc);
        SetMapMode(hdc, MM_TEXT);
        let scale = dpi as i32;
        let px = x * scale / 96;
        let py = y * scale / 96;
        let psize = size * scale / 96;
        let clip = CreateEllipticRgn(px, py, px + psize, py + psize);
        SelectClipRgn(hdc, clip);
        let mut graphics: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(hdc, &mut graphics) == 0 && !graphics.is_null() {
            GdipDrawImageRectI(graphics, image, px, py, psize, psize);
            GdipDeleteGraphics(graphics);
        }
        DeleteObject(clip as HGDIOBJ);
        RestoreDC(hdc, saved);
        GdipDisposeImage(image);
    }
}

unsafe fn draw_actions(hdc: HDC, width: i32, pinned: bool) {
    unsafe {
        let color = rgb(174, 182, 188);
        let centers = [width - 109, width - 77, width - 45, width - 14];
        let pin_x = centers[0];
        if pinned {
            line(hdc, pin_x - 4, 15, pin_x + 4, 15, color, 1);
            line(hdc, pin_x - 2, 15, pin_x - 2, 21, color, 1);
            line(hdc, pin_x + 2, 15, pin_x + 2, 21, color, 1);
            line(hdc, pin_x - 5, 21, pin_x + 5, 21, color, 1);
            line(hdc, pin_x, 21, pin_x, 28, color, 1);
        } else {
            line(hdc, pin_x - 5, 14, pin_x + 5, 26, color, 1);
        }
        let refresh_x = centers[1];
        line(hdc, refresh_x - 5, 16, refresh_x + 4, 16, color, 1);
        line(hdc, refresh_x + 4, 16, refresh_x + 4, 20, color, 1);
        line(hdc, refresh_x + 5, 24, refresh_x - 4, 24, color, 1);
        line(hdc, refresh_x - 4, 24, refresh_x - 4, 20, color, 1);
        line(hdc, centers[2] - 5, 24, centers[2] + 5, 24, color, 1);
        line(hdc, centers[3] - 4, 16, centers[3] + 4, 24, color, 1);
        line(hdc, centers[3] + 4, 16, centers[3] - 4, 24, color, 1);
    }
}

unsafe fn draw_meter(hdc: HDC, fonts: &PaintResources, index: usize, quota: Option<&QuotaWindow>, top: i32, width: i32) {
    unsafe {
        let tone = if index == 0 { rgb(142, 231, 178) } else { rgb(244, 201, 120) };
        let used = quota.map(|q| q.used_percent.round().clamp(0.0, 100.0) as i32).unwrap_or(0);
        let remaining = 100 - used;
        let label = quota.map(|q| quota_label(q.window_minutes)).unwrap_or_else(|| "Codex 额度".into());
        text(hdc, &label, RECT { left: 14, top, right: width - 75, bottom: top + 18 }, rgb(220, 225, 228), fonts.regular, 0x20);
        text(hdc, &quota.map(|_| format!("{remaining}%")).unwrap_or_else(|| "--".into()), RECT { left: width - 70, top, right: width - 14, bottom: top + 18 }, tone, fonts.semibold, 0x22);
        fill_round(hdc, RECT { left: 14, top: top + 21, right: width - 14, bottom: top + 26 }, 5, rgb(48, 54, 59));
        if quota.is_some() {
            let fill_width = (width - 28) * remaining / 100;
            if fill_width > 0 {
                fill_round(hdc, RECT { left: 14, top: top + 21, right: 14 + fill_width.max(5), bottom: top + 26 }, 5, tone);
            }
        }
        text(hdc, &quota.map(|_| format!("已用 {used}%")).unwrap_or_else(|| "已用 --".into()), RECT { left: 14, top: top + 30, right: 105, bottom: top + 47 }, rgb(125, 135, 142), fonts.small, 0x20);
        let reset = quota.map(|q| countdown(q.resets_at)).unwrap_or_else(|| "等待数据".into());
        let clock = rgb(125, 135, 142);
        let clock_x = width - 161;
        let stock_brush = GetStockObject(5);
        let old_brush = SelectObject(hdc, stock_brush);
        let pen = CreatePen(PS_SOLID, 1, clock);
        let old_pen = SelectObject(hdc, pen as HGDIOBJ);
        Ellipse(hdc, clock_x, top + 32, clock_x + 11, top + 43);
        MoveToEx(hdc, clock_x + 5, top + 34, null_mut());
        LineTo(hdc, clock_x + 5, top + 38);
        LineTo(hdc, clock_x + 8, top + 39);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        DeleteObject(pen as HGDIOBJ);
        text(hdc, &reset, RECT { left: width - 146, top: top + 30, right: width - 14, bottom: top + 47 }, clock, fonts.small, 0x22 | 0x8000);
    }
}

fn point_from_lparam(lparam: LPARAM) -> POINT {
    POINT { x: (lparam as u32 & 0xffff) as i16 as i32, y: ((lparam as u32 >> 16) & 0xffff) as i16 as i32 }
}

unsafe fn hit_test(hwnd: HWND, screen_point: POINT) -> LRESULT {
    unsafe {
        let mut rect: RECT = zeroed();
        GetWindowRect(hwnd, &mut rect);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let x = screen_point.x - rect.left;
        let y = screen_point.y - rect.top;
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        let border = dpi_scale(RESIZE_BORDER, dpi);
        let left = x < border;
        let right = x >= w - border;
        let top = y < border;
        let bottom = y >= h - border;
        if top && left { return HTTOPLEFT as isize }
        if top && right { return HTTOPRIGHT as isize }
        if bottom && left { return HTBOTTOMLEFT as isize }
        if bottom && right { return HTBOTTOMRIGHT as isize }
        if left { return HTLEFT as isize }
        if right { return HTRIGHT as isize }
        if top { return HTTOP as isize }
        if bottom { return HTBOTTOM as isize }
        if y < dpi_scale(TITLE_HEIGHT, dpi) {
            if x < w - dpi_scale(124, dpi) { return HTCAPTION as isize }
        }
        HTCLIENT as isize
    }
}

unsafe fn state_mut(hwnd: HWND) -> Option<&'static mut AppState> {
    let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut AppState;
    unsafe { pointer.as_mut() }
}

unsafe fn resize_for_content(hwnd: HWND, state: &AppState) {
    unsafe {
        let mut bounds: RECT = zeroed();
        GetWindowRect(hwnd, &mut bounds);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let next_height = dpi_scale(state.preferred_height(), dpi);
        let current_height = bounds.bottom - bounds.top;
        if current_height == next_height {
            return;
        }
        SetWindowPos(
            hwnd,
            0,
            bounds.left,
            bounds.bottom - next_height,
            bounds.right - bounds.left,
            next_height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_CREATE => {
                let create = &*(lparam as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
                SetLayeredWindowAttributes(hwnd, 0, 228, LWA_ALPHA);
                SetTimer(hwnd, TIMER_ID, 1_000, None);
                if let Some(state) = state_mut(hwnd) {
                    state.refresh();
                    resize_for_content(hwnd, state);
                }
                update_round_region(hwnd);
                0
            }
            WM_NCCALCSIZE => 0,
            WM_GETMINMAXINFO => {
                let limits = &mut *(lparam as *mut MINMAXINFO);
                let dpi = GetDpiForWindow(hwnd).max(96);
                limits.ptMinTrackSize.x = dpi_scale(MIN_WIDTH, dpi);
                limits.ptMinTrackSize.y = dpi_scale(MIN_HEIGHT, dpi);
                0
            }
            WM_NCHITTEST => hit_test(hwnd, point_from_lparam(lparam)),
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(0, IDC_ARROW));
                1
            }
            WM_LBUTTONUP => {
                let point = point_from_lparam(lparam);
                let mut rect: RECT = zeroed();
                GetClientRect(hwnd, &mut rect);
                let dpi = GetDpiForWindow(hwnd).max(96);
                let x = dpi_unscale(point.x, dpi);
                let y = dpi_unscale(point.y, dpi);
                let width = dpi_unscale(rect.right, dpi);
                if y < TITLE_HEIGHT {
                    if x >= width - 31 {
                        SendMessageW(hwnd, WM_CLOSE, 0, 0);
                    } else if x >= width - 62 {
                        SendMessageW(hwnd, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
                    } else if x >= width - 124 {
                        if let Some(state) = state_mut(hwnd) {
                            if x < width - 93 {
                                state.pinned = !state.pinned;
                                SetWindowPos(hwnd, if state.pinned { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                            } else {
                                state.refresh();
                                if state.tibo.expanded {
                                    state.tibo.request_refresh();
                                }
                                resize_for_content(hwnd, state);
                            }
                        }
                        InvalidateRect(hwnd, null(), 0);
                    }
                } else if let Some(state) = state_mut(hwnd) {
                    let tibo_top = state.tibo_top();
                    if y >= tibo_top && y < tibo_top + 30 {
                        state.tibo.expanded = !state.tibo.expanded;
                        if state.tibo.expanded {
                            state.tibo.request_refresh();
                        }
                        resize_for_content(hwnd, state);
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                0
            }
            WM_TIMER => {
                if wparam == TIMER_ID {
                    let mut resized = false;
                    if let Some(state) = state_mut(hwnd) {
                        state.elapsed_seconds += 1;
                        if state.elapsed_seconds >= REFRESH_SECONDS {
                            state.refresh();
                            resized = true;
                        }
                        state.tibo.poll();
                        if state.tibo.expanded && !state.tibo.is_fetching() && state.tibo.refresh_due() {
                            state.tibo.request_refresh();
                        }
                        if resized {
                            resize_for_content(hwnd, state);
                        }
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_SIZE => {
                update_round_region(hwnd);
                if wparam != 1 {
                    if let Some(state) = state_mut(hwnd) { state.user_resized = true; }
                }
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                if let Some(state) = state_mut(hwnd) { paint(hwnd, state); }
                0
            }
            WM_DESTROY => {
                let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
                if !pointer.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(pointer));
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

unsafe fn update_round_region(hwnd: HWND) {
    unsafe {
        let mut rect: RECT = zeroed();
        GetClientRect(hwnd, &mut rect);
        let dpi = GetDpiForWindow(hwnd).max(96);
        let diameter = dpi_scale(CORNER_RADIUS * 2, dpi);
        let region = CreateRoundRectRgn(0, 0, rect.right + 1, rect.bottom + 1, diameter, diameter);
        SetWindowRgn(hwnd, region, 1);
    }
}

fn main() {
    slint_ui::run();
}

#[allow(dead_code)]
unsafe fn legacy_win32_main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut gdiplus_token = 0usize;
        let gdiplus_input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: 0,
            SuppressExternalCodecs: 0,
        };
        let gdiplus_ready = GdiplusStartup(&mut gdiplus_token, &gdiplus_input, null_mut()) == 0;
        let instance = GetModuleHandleW(null());
        let app_icon = LoadIconW(instance, 1usize as *const u16);
        let class_name = wide("CodexQuotaNativeWindow");
        let title = wide("Codex 额度");
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: app_icon,
            hCursor: LoadCursorW(0, IDC_ARROW),
            hbrBackground: 0 as HBRUSH,
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: app_icon,
        };
        if RegisterClassExW(&class) == 0 { return; }

        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST);
        let mut monitor_info: MONITORINFO = zeroed();
        monitor_info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut monitor_info);
        let dpi = GetDpiForSystem().max(96);
        let window_width = dpi_scale(WIDTH, dpi);
        let window_height = dpi_scale(HEIGHT, dpi);
        let margin = dpi_scale(20, dpi);
        let x = monitor_info.rcWork.right - window_width - margin;
        let y = monitor_info.rcWork.bottom - window_height - margin;
        let state = Box::into_raw(Box::new(AppState::new()));
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST,
            class_name.as_ptr(), title.as_ptr(), WS_POPUP | WS_THICKFRAME,
            x, y, window_width, window_height, 0, 0, instance, state.cast(),
        );
        if hwnd == 0 {
            drop(Box::from_raw(state));
            return;
        }
        ShowWindow(hwnd, SW_SHOW);
        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, 0, 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        if gdiplus_ready {
            GdiplusShutdown(gdiplus_token);
        }
    }
}
