use std::{cell::{Cell, RefCell}, path::Path, rc::Rc, time::Duration};

use slint::{winit_030::{winit::{dpi::{PhysicalPosition, PhysicalSize}, event::{ElementState, MouseButton, WindowEvent}, window::WindowLevel}, EventResult, WinitWindowAccessor}, ComponentHandle, Image, SharedString, Timer, TimerMode};
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA}};

use crate::{countdown, freshness, post_age, quota_label, AppState, QuotaWindow, REFRESH_SECONDS};

slint::slint! {
    import { ScrollView } from "std-widgets.slint";
    component IconAction inherits Rectangle {
        in property <string> glyph;
        in property <string> hint;
        callback invoked;
        width: 34px;
        height: 32px;
        border-radius: 8px;
        background: tap.has-hover ? #ffffff12 : transparent;
        Text {
            text: glyph;
            color: #bdc6ca;
            font-size: 16px;
            horizontal-alignment: center;
            vertical-alignment: center;
        }
        tap := TouchArea { clicked => { root.invoked(); } }
    }

    component PinAction inherits Rectangle {
        in property <bool> pinned;
        callback invoked;
        width: 34px;
        height: 32px;
        border-radius: 8px;
        background: tap.has-hover ? #ffffff12 : transparent;
        Path { x: 9px; y: 7px; width: 16px; height: 18px; commands: "M 5 1 L 11 1 L 11 7 L 14 10 L 14 11 L 2 11 L 2 10 L 5 7 Z M 8 11 L 8 17"; fill: transparent; stroke: root.pinned ? #a6e7c2ff : #bdc6caff; stroke-width: 1.4px; }
        if !root.pinned : Path { x: 9px; y: 8px; width: 16px; height: 16px; commands: "M 2 2 L 14 14"; fill: transparent; stroke: #bdc6caff; stroke-width: 1.4px; }
        tap := TouchArea { clicked => { root.invoked(); } }
    }

    component RefreshAction inherits Rectangle {
        callback invoked;
        width: 34px;
        height: 32px;
        border-radius: 8px;
        background: tap.has-hover ? #ffffff12 : transparent;
        Path {
            x: 9px;
            y: 8px;
            width: 16px;
            height: 16px;
            commands: "M 13 6 C 12 3 9 2 6 3 C 3 4 2 7 3 10 C 4 13 7 14 10 13 C 11 13 12 12 13 11 M 13 2 L 13 6 L 9 6";
            fill: transparent;
            stroke: #a6e7c2ff;
            stroke-width: 1.4px;
        }
        tap := TouchArea { clicked => { root.invoked(); } }
    }

    component Meter inherits Rectangle {
        in property <string> label;
        in property <string> reset-label;
        in property <int> remaining;
        width: 100%;
        height: 61px;
        Text { x: 0; y: 0; width: parent.width; height: 20px; text: label; color: #e5eaeb; font-size: 14px; font-weight: 600; }
        Text { x: 0; y: 22px; width: parent.width; height: 14px; text: "可用 " + remaining + "%"; color: #98a4a9; font-size: 11px; }
        Text { x: parent.width - 112px; y: 0; width: 112px; height: 20px; text: remaining + "%"; color: #a6e7c2ff; font-size: 16px; font-weight: 700; horizontal-alignment: right; }
        Rectangle { x: 0; y: 39px; width: parent.width; height: 6px; border-radius: 3px; background: #3a4348;
            Rectangle { x: 0; y: 0; width: parent.width * remaining / 100; height: parent.height; border-radius: 3px; background: #a6e7c2ff; }
        }
        Text { x: 0; y: 47px; width: parent.width; height: 14px; text: reset-label; color: #7e8a91; font-size: 10px; horizontal-alignment: right; }
    }

    component FeedPreview inherits Rectangle {
        in property <string> post-text;
        in property <string> post-age;
        in property <int> post-lines: 2;
        in property <image> avatar;
        in property <image> media;
        in property <bool> has-media;
        in property <bool> show-setup;
        width: 100%;
        callback open-browser;
        height: show-setup ? 124px : (has-media ? 140px + post-lines * 14px : 58px + post-lines * 14px);
        border-radius: 10px;
        background: #ffffff0b;
        border-width: 1px;
        border-color: #ffffff10;
        avatar-mask := Rectangle { x: 12px; y: 12px; width: 32px; height: 32px; border-radius: 16px; clip: true; background: #a6e7c2ff;
            Image { width: parent.width; height: parent.height; source: avatar; image-fit: cover; }
        }
        Text { x: 54px; y: 13px; width: 120px; height: 18px; text: "Tibo"; color: #e8eeee; font-size: 13px; font-weight: 600; }
        Text { x: parent.width - 85px; y: 14px; width: 72px; height: 16px; text: post-age; color: #8d999e; font-size: 10px; horizontal-alignment: right; }
        Text { x: 14px; y: 50px; width: parent.width - 28px; height: post-lines * 14px; text: post-text; color: #c8d0d2; font-size: 11px; wrap: word-wrap; overflow: elide; }
        if root.has-media : Rectangle { x: 12px; y: 54px + post-lines * 14px; width: parent.width - 24px; height: 74px; border-radius: 8px; clip: true; background: #161c1eff;
            Image { width: parent.width; height: parent.height; source: root.media; image-fit: cover; }
        }
        if root.show-setup : Rectangle { x: 12px; y: 94px; width: parent.width - 24px; height: 22px; border-radius: 6px; background: browser-tap.has-hover ? #a6e7c222 : #ffffff0d;
            Text { width: parent.width; height: parent.height; text: "打开 Chrome 扩展文件夹"; color: #a6e7c2ff; font-size: 10px; horizontal-alignment: center; vertical-alignment: center; }
            browser-tap := TouchArea { clicked => { root.open-browser(); } }
        }
    }

    export component QuotaApp inherits Window {
        title: "Codex 额度";
        no-frame: true;
        always-on-top: true;
        resize-border-width: 8px;
        background: transparent;
        min-width: 280px;
        min-height: root.feed-expanded ? 506px : 285px;
        preferred-width: 352px;
        preferred-height: root.feed-expanded ? 506px : 285px;

        in-out property <int> remaining: 0;
        in-out property <string> quota-label: "7 天额度";
        in-out property <string> reset-label: "等待额度快照";
        in-out property <string> freshness: "正在同步";
        in-out property <string> status: "每 15 秒自动同步";
        in-out property <bool> feed-expanded: false;
        in-out property <int> post-count: 0;
        in-out property <string> post-text-1: "展开后加载 Tibo 的最新动态";
        in-out property <string> post-age-1: "";
        in-out property <int> post-lines-1: 2;
        in-out property <string> post-text-2: "";
        in-out property <string> post-age-2: "";
        in-out property <int> post-lines-2: 2;
        in-out property <string> post-text-3: "";
        in-out property <string> post-age-3: "";
        in-out property <int> post-lines-3: 2;
        in-out property <image> post-image-1;
        in-out property <image> post-image-2;
        in-out property <image> post-image-3;
        in-out property <bool> post-1-has-media: false;
        in-out property <bool> post-2-has-media: false;
        in-out property <bool> post-3-has-media: false;
        in-out property <image> avatar;
        in-out property <bool> show-extension-setup: true;
        callback refresh;
        callback toggle-feed;
        callback refresh-feed;
        callback open-browser-sync;
        in-out property <bool> pinned: true;
        callback minimize-window;
        callback toggle-pin;
        callback close-app;

        Rectangle {
            width: parent.width;
            height: parent.height;
            border-radius: 16px;
            clip: true;
            background: #1c2225ff;
            border-width: 1px;
            border-color: #ffffff18;

            Rectangle { x: 0; y: 0; width: parent.width; height: 48px; background: #121719ff;
                Text { x: 18px; y: 0; width: 140px; height: parent.height; text: "●  Codex 额度"; color: #e9eeef; font-size: 16px; font-weight: 700; vertical-alignment: center; }
                Text { x: 142px; y: 0; width: 42px; height: parent.height; text: "Plus"; color: #abb5ba; font-size: 11px; font-weight: 600; vertical-alignment: center; }
                pin-button := PinAction { x: parent.width - 104px; y: 8px; pinned: root.pinned; invoked => { root.toggle-pin(); } }
                minimize-button := IconAction { x: parent.width - 70px; y: 8px; glyph: "-"; hint: "最小化"; invoked => { root.minimize-window(); } }
                close-button := IconAction { x: parent.width - 36px; y: 8px; glyph: "x"; hint: "关闭"; invoked => { root.close-app(); } }
            }
            Rectangle { x: 16px; y: 65px; width: parent.width - 32px; height: 72px; border-radius: 10px; background: #232a2dff;
                Text { x: 14px; y: 13px; width: 95px; height: 18px; text: "当前可用"; color: #aeb9bd; font-size: 13px; }
                Text { x: 14px; y: 31px; width: 135px; height: 34px; text: root.remaining + "%"; color: #a6e7c2ff; font-size: 30px; font-weight: 700; }
                Text { x: parent.width - 135px; y: 25px; width: 120px; height: 24px; text: root.freshness; color: #aeb9bd; font-size: 12px; horizontal-alignment: right; vertical-alignment: center; }
            }
            meter := Meter { x: 20px; y: 151px; width: parent.width - 40px; label: root.quota-label; reset-label: root.reset-label; remaining: root.remaining; }
            Rectangle { x: 14px; y: 220px; width: parent.width - 28px; height: 1px; background: #ffffff12; }
            feed-toggle := Rectangle { x: 14px; y: 223px; width: parent.width - 28px; height: 28px; border-radius: 8px; background: feed-tap.has-hover || toggle-tap.has-hover ? #ffffff0c : transparent;
                Text { x: 9px; y: 0; width: 130px; height: parent.height; text: "●  Tibo 动态"; color: #d7e0e1; font-size: 12px; font-weight: 600; vertical-alignment: center; }
                Text { x: parent.width - 82px; y: 0; width: 74px; height: parent.height; text: root.feed-expanded ? "收起  ˄" : "展开  ˅"; color: #a6e7c2ff; font-size: 11px; horizontal-alignment: right; vertical-alignment: center; }
                refresh-button := RefreshAction { x: parent.width - 116px; y: -2px; invoked => { root.refresh-feed(); } }
                feed-tap := TouchArea { x: 0; y: 0; width: parent.width - 116px; height: parent.height; clicked => { root.toggle-feed(); } }
                toggle-tap := TouchArea { x: parent.width - 82px; y: 0; width: 82px; height: parent.height; clicked => { root.toggle-feed(); } }
            }
            if root.feed-expanded : ScrollView { x: 20px; y: 259px; width: parent.width - 40px; height: parent.height - 295px; viewport-width: parent.width; viewport-height: root.show-extension-setup ? 124px : (root.post-count == 1 ? (root.post-1-has-media ? 140px + root.post-lines-1 * 14px : 58px + root.post-lines-1 * 14px) : (root.post-count == 2 ? (root.post-1-has-media ? 146px + root.post-lines-1 * 14px : 64px + root.post-lines-1 * 14px) + (root.post-2-has-media ? 140px + root.post-lines-2 * 14px : 58px + root.post-lines-2 * 14px) : (root.post-1-has-media ? 146px + root.post-lines-1 * 14px : 64px + root.post-lines-1 * 14px) + (root.post-2-has-media ? 146px + root.post-lines-2 * 14px : 64px + root.post-lines-2 * 14px) + (root.post-3-has-media ? 140px + root.post-lines-3 * 14px : 58px + root.post-lines-3 * 14px))); mouse-drag-pan-enabled: true; vertical-scrollbar-policy: always-on; horizontal-scrollbar-policy: always-off;
                if root.show-extension-setup : FeedPreview { x: 0; y: 0; width: parent.width; post-text: root.post-text-1; post-age: root.post-age-1; avatar: root.avatar; show-setup: true; open-browser => { root.open-browser-sync(); } }
                if root.post-count >= 1 : FeedPreview { x: 0; y: 0; width: parent.width; post-text: root.post-text-1; post-age: root.post-age-1; post-lines: root.post-lines-1; avatar: root.avatar; media: root.post-image-1; has-media: root.post-1-has-media; show-setup: false; }
                if root.post-count >= 2 : FeedPreview { x: 0; y: root.post-1-has-media ? 146px + root.post-lines-1 * 14px : 64px + root.post-lines-1 * 14px; width: parent.width; post-text: root.post-text-2; post-age: root.post-age-2; post-lines: root.post-lines-2; avatar: root.avatar; media: root.post-image-2; has-media: root.post-2-has-media; show-setup: false; }
                if root.post-count >= 3 : FeedPreview { x: 0; y: (root.post-1-has-media ? 146px + root.post-lines-1 * 14px : 64px + root.post-lines-1 * 14px) + (root.post-2-has-media ? 146px + root.post-lines-2 * 14px : 64px + root.post-lines-2 * 14px); width: parent.width; post-text: root.post-text-3; post-age: root.post-age-3; post-lines: root.post-lines-3; avatar: root.avatar; media: root.post-image-3; has-media: root.post-3-has-media; show-setup: false; }
            }
            Rectangle { x: 0; y: parent.height - 26px; width: parent.width; height: 26px; background: #121719ff;
                Text { x: 18px; width: parent.width - 36px; height: parent.height; text: root.status; color: #879398; font-size: 10px; vertical-alignment: center; }
            }
        }
    }
}

fn load_avatar(path: Option<&Path>) -> Image {
    path.and_then(|path| Image::load_from_path(path).ok()).unwrap_or_default()
}

fn load_media(path: Option<&Path>) -> Image {
    path.and_then(|path| Image::load_from_path(path).ok()).unwrap_or_default()
}

fn post_line_count(text: &str) -> i32 {
    const UNITS_PER_LINE: usize = 42;
    let mut lines = 0usize;

    for paragraph in text.lines() {
        let mut units = 0usize;
        for character in paragraph.chars() {
            units += if character.is_ascii() { 1 } else { 2 };
        }
        lines += (units.max(1) + UNITS_PER_LINE - 1) / UNITS_PER_LINE;
    }

    lines.max(2).min(12) as i32
}

fn apply_state(ui: &QuotaApp, state: &AppState) {
    let quota = state.snapshot.as_ref().and_then(|snapshot| snapshot.windows.first()).cloned().unwrap_or(QuotaWindow {
        used_percent: 0.0, window_minutes: 10_080, resets_at: 0,
    });
    let remaining = (100.0 - quota.used_percent).round().clamp(0.0, 100.0) as i32;
    ui.set_remaining(remaining);
    ui.set_quota_label(quota_label(quota.window_minutes).into());
    ui.set_reset_label(countdown(quota.resets_at).into());
    ui.set_freshness(state.snapshot.as_ref().map(|snapshot| freshness(snapshot.captured_at)).unwrap_or_else(|| "等待 Codex 快照".into()).into());
    ui.set_status(state.error.clone().unwrap_or_else(|| "每 15 秒自动同步".into()).into());
    ui.set_feed_expanded(state.tibo.expanded);
    ui.set_show_extension_setup(state.tibo.posts.is_empty());
    ui.set_post_count(state.tibo.posts.len().min(3) as i32);
    let post_text = |index: usize| -> SharedString { state.tibo.posts.get(index).map(|post| post.text.clone().into()).unwrap_or_default() };
    let post_age = |index: usize| -> SharedString { state.tibo.posts.get(index).map(|post| post_age(post.created_at).into()).unwrap_or_default() };
    ui.set_post_text_1(post_text(0));
    ui.set_post_age_1(post_age(0));
    ui.set_post_lines_1(state.tibo.posts.first().map(|post| post_line_count(&post.text)).unwrap_or(2));
    ui.set_post_text_2(post_text(1));
    ui.set_post_age_2(post_age(1));
    ui.set_post_lines_2(state.tibo.posts.get(1).map(|post| post_line_count(&post.text)).unwrap_or(2));
    ui.set_post_text_3(post_text(2));
    ui.set_post_age_3(post_age(2));
    ui.set_post_lines_3(state.tibo.posts.get(2).map(|post| post_line_count(&post.text)).unwrap_or(2));
    ui.set_post_1_has_media(state.tibo.posts.first().and_then(|post| post.media_path.as_ref()).is_some());
    ui.set_post_2_has_media(state.tibo.posts.get(1).and_then(|post| post.media_path.as_ref()).is_some());
    ui.set_post_3_has_media(state.tibo.posts.get(2).and_then(|post| post.media_path.as_ref()).is_some());
    ui.set_post_image_1(load_media(state.tibo.posts.first().and_then(|post| post.media_path.as_deref())));
    ui.set_post_image_2(load_media(state.tibo.posts.get(1).and_then(|post| post.media_path.as_deref())));
    ui.set_post_image_3(load_media(state.tibo.posts.get(2).and_then(|post| post.media_path.as_deref())));
    if state.tibo.posts.is_empty() {
        ui.set_post_text_1(state.tibo.error.clone().unwrap_or_else(|| "展开后加载 Tibo 的最新动态".into()).into());
    }
    ui.set_avatar(load_avatar(state.tibo.avatar_path.as_deref()));
}

fn resize_for_feed(ui: &QuotaApp, expanded: bool) {
    ui.window().with_winit_window(|window| {
        let current = window.inner_size();
        let height = (if expanded { 506.0 } else { 285.0 }) * window.scale_factor();
        let height = height.round() as u32;
        let _ = window.request_inner_size(PhysicalSize::new(current.width, height));
    });
}

pub fn run() {
    crate::start_extension_listener();
    let ui = QuotaApp::new().expect("无法创建 Slint 窗口");
    let position_ui = ui.as_weak();
    let position_timer = Timer::default();
    position_timer.start(TimerMode::SingleShot, Duration::from_millis(80), move || {
        if let Some(ui) = position_ui.upgrade() { place_initial_window(&ui); }
    });
    let cursor_position = Rc::new(Cell::new((-1.0f64, -1.0f64)));
    let drag_cursor = cursor_position.clone();
    ui.window().on_winit_window_event(move |slint_window, event| {
        match event {
            WindowEvent::CursorMoved { position, .. } => cursor_position.set((position.x, position.y)),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                let (x, y) = drag_cursor.get();
                slint_window.with_winit_window(|window| {
                    let scale = window.scale_factor();
                    if y < 48.0 * scale && x < window.inner_size().width as f64 - 108.0 * scale {
                        let _ = window.drag_window();
                    }
                });
            }
            _ => {}
        }
        EventResult::Propagate
    });
    let state = Rc::new(RefCell::new(AppState::new()));
    state.borrow_mut().refresh();
    apply_state(&ui, &state.borrow());

    let refresh_state = state.clone();
    let refresh_ui = ui.as_weak();
    ui.on_refresh(move || {
        let mut state = refresh_state.borrow_mut();
        state.refresh();
        if let Some(ui) = refresh_ui.upgrade() { apply_state(&ui, &state); }
    });

    let toggle_state = state.clone();
    let toggle_ui = ui.as_weak();
    ui.on_toggle_feed(move || {
        let mut state = toggle_state.borrow_mut();
        state.tibo.expanded = !state.tibo.expanded;
        if state.tibo.expanded { state.tibo.request_refresh(); }
        if let Some(ui) = toggle_ui.upgrade() {
            resize_for_feed(&ui, state.tibo.expanded);
            apply_state(&ui, &state);
        }
    });

    let feed_refresh_state = state.clone();
    let feed_refresh_ui = ui.as_weak();
    ui.on_refresh_feed(move || {
        crate::request_extension_refresh();
        let mut state = feed_refresh_state.borrow_mut();
        state.tibo.expanded = true;
        state.tibo.error = None;
        state.tibo.queue_manual_refresh();
        if let Some(ui) = feed_refresh_ui.upgrade() {
            resize_for_feed(&ui, true);
            apply_state(&ui, &state);
        }
    });

    let browser_state = state.clone();
    let browser_ui = ui.as_weak();
    ui.on_open_browser_sync(move || {
        let mut state = browser_state.borrow_mut();
        state.tibo.error = match crate::open_extension_folder() {
            Ok(()) => Some("请在 Chrome 扩展页面加载此文件夹，然后打开 Tibo 页面".into()),
            Err(error) => Some(error),
        };
        state.tibo.fetched_at = None;
        if let Some(ui) = browser_ui.upgrade() { apply_state(&ui, &state); }
    });

    let minimize_ui = ui.as_weak();
    ui.on_minimize_window(move || {
        if let Some(ui) = minimize_ui.upgrade() {
            ui.window().with_winit_window(|window| window.set_minimized(true));
        }
    });

    let pinned = Rc::new(Cell::new(true));
    let pin_state = pinned.clone();
    let pin_ui = ui.as_weak();
    ui.on_toggle_pin(move || {
        let next = !pin_state.get();
        pin_state.set(next);
        if let Some(ui) = pin_ui.upgrade() {
            ui.set_pinned(next);
            ui.window().with_winit_window(|window| {
                window.set_window_level(if next { WindowLevel::AlwaysOnTop } else { WindowLevel::Normal });
            });
        }
    });

    let close_ui = ui.as_weak();
    ui.on_close_app(move || {
        if let Some(ui) = close_ui.upgrade() {
            ui.window().with_winit_window(|window| {
                if let Ok(position) = window.outer_position() { crate::save_window_position(position.x, position.y); }
            });
            let _ = ui.hide();
        }
    });

    let tick_state = state.clone();
    let tick_ui = ui.as_weak();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        let mut state = tick_state.borrow_mut();
        state.elapsed_seconds += 1;
        if state.elapsed_seconds >= REFRESH_SECONDS { state.refresh(); }
        let changed = state.tibo.poll();
        if state.tibo.expanded && !state.tibo.is_fetching() && state.tibo.refresh_due() { state.tibo.request_refresh(); }
        if changed || state.elapsed_seconds % 5 == 0 {
            if let Some(ui) = tick_ui.upgrade() {
                apply_state(&ui, &state);
            }
        }
    });

    ui.run().expect("Slint 事件循环启动失败");
}

fn primary_work_area() -> Option<RECT> {
    let mut area = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { (SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0) != 0).then_some(area) }
}

fn place_initial_window(ui: &QuotaApp) {
    ui.window().with_winit_window(|window| {
        if let Some((x, y)) = crate::read_window_position() {
            window.set_outer_position(PhysicalPosition::new(x, y));
        } else if let Some(work_area) = primary_work_area() {
            let size = window.outer_size();
            let margin = (16.0 * window.scale_factor()).round() as i32;
            let x = work_area.right - size.width as i32 - margin;
            let y = work_area.bottom - size.height as i32 - margin;
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
    });
}
