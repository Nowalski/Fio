//! Win32 window ownership, input routing and accessibility.
use super::{
    layout::{FOOT, TOP},
    *,
};
use std::os::windows::fs::MetadataExt;
use std::process::ExitCode;
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW};
use windows_sys::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;
const CLASS: windows_sys::core::PCWSTR = w!("Fio.Cinema.1");
pub fn run(args: Launch) -> Result<ExitCode, String> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let com = CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as _,
        );
        if com < 0 {
            return Err(format!("Windows COM initialization failed: {com:X}"));
        }
        let result = launch(args);
        CoUninitialize();
        result
    }
}
fn first_local_file(inputs: &[PathBuf]) -> Option<PathBuf> {
    use std::path::{Component, Prefix};
    let [path] = inputs else { return None };
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) if path.is_absolute() => drive,
        _ => return None,
    };
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED
        || !core::is_media(path)
        || core::is_sub(path)
        || crate::media::extension(path, crate::media::LISTS)
        || crate::media::extension(path, crate::media::QUEUES)
    {
        return None;
    }
    let path = crate::media::normalize(path)?;
    // Leave playlists, file-system indirections, and unsupported or missing
    // inputs on the scanning path rather than blocking window creation for them.
    let meta = std::fs::symlink_metadata(&path).ok()?;
    (meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0).then_some(path)
}

unsafe fn launch(args: Launch) -> Result<ExitCode, String> {
    crate::startup::mark("shell_start");
    InitCommonControlsEx(&INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
        dwICC: ICC_STANDARD_CLASSES | ICC_WIN95_CLASSES | ICC_BAR_CLASSES,
    });
    let module = GetModuleHandleW(null());
    let class = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(proc),
        hInstance: module,
        lpszClassName: CLASS,
        hIcon: LoadIconW(module, 1 as _),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err("Could not register the Fio window.".into());
    }
    let dpi = GetDpiForSystem() as i32;
    let mut work = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as _, 0);
    let width = px(1180, dpi).min(work.right - work.left - 32).max(640);
    let height = px(775, dpi).min(work.bottom - work.top - 32).max(475);
    let hwnd = CreateWindowExW(
        WS_EX_CONTROLPARENT,
        CLASS,
        w!("Fio Player"),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        width,
        height,
        null_mut(),
        null_mut(),
        module,
        null(),
    );
    if hwnd.is_null() {
        return Err("Could not create the Fio window.".into());
    }
    for (attr, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, 1u32),
        (DWMWA_CAPTION_COLOR, rgb(BG)),
        (DWMWA_TEXT_COLOR, rgb(MUTED)),
    ] {
        DwmSetWindowAttribute(hwnd, attr as _, &value as *const _ as _, 4);
    }
    DragAcceptFiles(hwnd, 1);
    let host = || {
        CreateWindowExW(
            0,
            w!("STATIC"),
            w!(""),
            SS_BLACKRECT | WS_DISABLED | WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            640,
            360,
            hwnd,
            null_mut(),
            module,
            null(),
        )
    };
    let video = host();
    let video_b = host();
    let tip = CreateWindowExW(
        WS_EX_TOPMOST,
        TOOLTIPS_CLASSW,
        null(),
        WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
        0,
        0,
        0,
        0,
        hwnd,
        null_mut(),
        module,
        null(),
    );
    if !tip.is_null() {
        // Dark tooltips over the dark player, wrapping long ones.
        windows_sys::Win32::UI::Controls::SetWindowTheme(tip, w!("DarkMode_Explorer"), null());
        SendMessageW(
            tip,
            TTM_SETMAXTIPWIDTH,
            0,
            px(360, GetDpiForWindow(hwnd).max(96) as i32) as isize,
        );
    }
    if video.is_null() || video_b.is_null() {
        DestroyWindow(hwnd);
        return Err("Video host unavailable".into());
    }
    let settings = if args.private {
        let mut private_settings = Settings::default();
        private_settings.history = false;
        private_settings
    } else {
        Settings::load()
    };
    let placement = settings.window;
    let hardware = settings.hardware && !args.software;
    let first = if args.owned {
        None
    } else {
        first_local_file(&args.files)
    };
    let initial_resume = first.as_ref().and_then(|p| settings.resume_candidate(p));
    if first.is_some() {
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client);
        let d = GetDpiForWindow(hwnd).max(96) as i32;
        let top = px(TOP, d);
        SetWindowPos(
            video,
            null_mut(),
            0,
            top,
            client.right.max(1),
            (client.bottom - top - px(FOOT, d)).max(1),
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    crate::startup::mark("shell_hosts_ready");
    let engine = Engine::start(
        hwnd as _,
        video as _,
        (width as u32, height as u32),
        args.owned,
        args.mute,
        hardware,
        settings.volume,
    );
    // The main player may boost on direct user input; comparison B and
    // other engine clients keep their normal 100% ceiling.
    engine.run(&["set", "volume-max", "150"]);
    if settings.dialogue_boost {
        engine.send(Command::Control(crate::dialogue::command(true)));
    }
    if settings.replay_gain {
        engine.run(&["set", "replaygain", crate::dialogue::replay_gain(true)]);
    }
    if settings.stereo_mix {
        engine.run(&["set", "audio-channels", crate::dialogue::stereo(true)]);
    }
    // Before the first file, which would otherwise pick its tracks and
    // output without them.
    engine.run(&["set", "alang", settings.audio_lang.mpv()]);
    engine.run(&["set", "slang", settings.sub_lang.mpv()]);
    if !settings.audio_device.is_empty() {
        engine.send(Command::AudioDevice(Some(settings.audio_device.clone())));
    }
    if let Some(path) = first.as_ref() {
        engine.send(Command::Open(
            1,
            crate::media::Source::File(path.clone()),
            args.paused,
            initial_resume,
        ));
        SetWindowTextW(
            hwnd,
            wide(&format!("{}  ·  Fio Player", title(path))).as_ptr(),
        );
        crate::startup::mark("shell_scan_ready");
    }
    for &(id, label) in BUTTONS.iter().filter(|(id, _)| !tool::is_control(*id)) {
        create_button(hwnd, tip, id, label);
    }
    let state = State {
        muted: args.mute,
        paused: true,
        speed: 1.,
        volume: settings.volume,
        ..Default::default()
    };
    let mut app = App {
        hwnd,
        tip,
        video,
        video_b,
        dpi: 0,
        w: width,
        h: height,
        drawer: Drawer::None,
        boost_warned: false,
        shape: Default::default(),
        aspect: Default::default(),
        captions_hidden: false,
        audio_devices: Vec::new(),
        audio_device: String::new(),
        device_menu: Default::default(),
        tracks_pending: false,
        tracks_auto: None,
        tracks_saved: Default::default(),
        aspect_sent: Default::default(),
        viewing: Default::default(),
        scopes: Default::default(),
        decode: Default::default(),
        hdr: Default::default(),
        picture: Default::default(),
        picture_sent: Default::default(),
        picture_problem: None,
        tool: Default::default(),
        full: None,
        pin_window: false,
        hud: hud::Hud::new(hud::create(hwnd, module)),
        mini: false,
        expanded_size: None,
        mini_size: None,
        expand_on_restore: false,
        moving: false,
        paused_for_minimize: false,
        minimize_check: false,
        engine,
        state,
        a_seen: Instant::now(),
        checkpoint_at: Instant::now(),
        info: Info::default(),
        ready: false,
        loaded: false,
        closing: false,
        dead: false,
        hardware,
        audio_reconnect: None,
        private: args.private,
        owned: args.owned,
        settings,
        queue: Queue::default(),
        queue_finish: Default::default(),
        stream: None,
        live_clock: Default::default(),
        rejoin_pause: None,
        source_generation: u64::from(first.is_some()),
        source_identity: None,
        native_transport: Default::default(),
        taskbar_created: RegisterWindowMessageW(w!("TaskbarButtonCreated")),
        update_task: None,
        update_offer: None,
        update_page: None,
        update_message: String::new(),
        update_ready: None,
        update_progress: None,
        pending_update_install: false,
        journal: Journal::default(),
        initial_b: args.compare,
        captions_next: Vec::new(),
        lab_drop: Default::default(),
        demo: std::env::current_exe().ok().and_then(|exe| {
            let pair = [
                exe.with_file_name("Fio-Demo-A.mp4"),
                exe.with_file_name("Fio-Demo-B.mp4"),
            ];
            pair.iter().all(|p| p.is_file()).then_some(pair)
        }),
        job: None,
        compare: None,
        retiring: None,
        drag: None,
        hover: None,
        preview: Default::default(),
        intro_scan: Default::default(),
        autosub: Default::default(),
        cues: Default::default(),
        crop: Default::default(),
        sleep: Default::default(),
        hold_speed: None,
        time_view: Default::default(),
        toast: None,
        fail: None,
        loading: false,
        skip_current_history: false,
        repeat: false,
        queue_repeat: false,
        pan: (0., 0.),
        last_scrub: None,
        mark: (None, None),
        last_fps_width: 0,
        advanced: None,
        clock_ends: Default::default(),
        painted_transport: [i64::MIN; 4],
        resume_preloaded: None,
        resume_identity: None,
        unsaved: Default::default(),
        return_from_review_exit: None,
        wheel_volume: 0.,
        bookmarks_for: None,
        click_toggled: false,
        seek_target: None,
        review_exit_error: None,
        legal_tab: Default::default(),
    };
    let early = first.is_some();
    if let Some(file) = first {
        app.skip_current_history = app.demo.as_ref().is_some_and(|pair| pair.contains(&file));
        app.queue.reset(vec![file]);
        app.queue.current = Some(0);
        app.loading = true;
        app.resume_preloaded = initial_resume.map(|(at, _)| at);
        app.resume_identity = initial_resume.map(|(_, identity)| identity);
    }
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    crate::startup::mark("shell_controls_ready");
    mutate(|a| {
        a.layout();
        if !early {
            a.scan(args.files, false, args.paused);
        }
    });
    // Where it was last time, fitted to the nearest monitor's work area,
    // and stepped down-right when another Fio window is already open.
    let restored = placement.is_some_and(|p| {
        // Placements use workspace coordinates: screen minus the primary
        // work area's origin.
        let (ox, oy) = (work.left, work.top);
        let (mut w, mut h) = (p.right - p.left, p.bottom - p.top);
        let (mut x, mut y) = (p.left + ox, p.top + oy);
        let near = MonitorFromRect(
            &RECT {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if near.is_null() || GetMonitorInfoW(near, &mut info) == 0 {
            return false;
        }
        let a = info.rcWork;
        let mut other = FindWindowExW(null_mut(), null_mut(), CLASS, null());
        while other == hwnd {
            other = FindWindowExW(null_mut(), other, CLASS, null());
        }
        if !other.is_null() {
            let step = GetSystemMetricsForDpi(SM_CYCAPTION, dpi as u32) + px(8, dpi);
            x += step;
            y += step;
        }
        w = w.min(a.right - a.left);
        h = h.min(a.bottom - a.top);
        x = x.clamp(a.left, a.right - w);
        y = y.clamp(a.top, a.bottom - h);
        let r = RECT {
            left: x - ox,
            top: y - oy,
            right: x - ox + w,
            bottom: y - oy + h,
        };
        let place = |show: SHOW_WINDOW_CMD| {
            SetWindowPlacement(
                hwnd,
                &WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as _,
                    showCmd: show as _,
                    rcNormalPosition: r,
                    ..Default::default()
                },
            ) != 0
        };
        // Moving to a monitor with another scale resizes the window by the
        // DPI ratio (WM_DPICHANGED); a second placement, now on that
        // monitor, restores the exact size.
        place(SW_HIDE)
            && place(if p.maximized {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOWNORMAL
            })
    });
    if !restored {
        ShowWindow(hwnd, SW_SHOWNORMAL);
    }
    UpdateWindow(hwnd);
    crate::startup::mark("shell_visible");
    let status = message_loop();
    let app = APP.with(|cell| cell.borrow_mut().take());
    // A download cancelled by quitting deletes its partial file when its
    // thread ends. The window is already hidden; give it a moment.
    if let Some(job) = app.as_ref().and_then(|a| a.update_task.as_ref()) {
        let _ = job.recv_timeout(Duration::from_secs(6));
    }
    DestroyWindow(hwnd);
    if let Some(a) = app {
        DeleteObject(a.tool.font);
    }
    Ok(status)
}

unsafe fn message_loop() -> ExitCode {
    let mut m = MSG::default();
    loop {
        match GetMessageW(&mut m, null_mut(), 0, 0) {
            -1 => return ExitCode::FAILURE,
            // Preserve TIMER_CLOSE's nonzero result through normal cleanup.
            0 => return ExitCode::from(m.wParam as u8),
            _ => {}
        }
        if (m.message == WM_KEYDOWN || m.message == WM_SYSKEYDOWN)
            && mutate(|a| {
                a.key(
                    m.wParam as u16,
                    m.message == WM_SYSKEYDOWN,
                    m.hwnd,
                    m.lParam,
                )
            })
            .unwrap_or(false)
        {
            continue;
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}

#[test]
fn normal_quit_and_shutdown_timeout_have_distinct_exit_codes() {
    unsafe {
        PostQuitMessage(0);
        assert_eq!(message_loop(), ExitCode::SUCCESS);
        PostQuitMessage(2);
        assert_eq!(message_loop(), ExitCode::from(2));
    }
}
unsafe fn down(k: u16) -> bool {
    GetKeyState(k as i32) < 0
}
impl App {
    /// The main window's keyboard stops in the order they are drawn, then
    /// any other tab stop.
    unsafe fn tab_order(&self) -> Vec<HWND> {
        const ORDER: &[usize] = &[
            OPEN,
            QUEUE,
            LAB,
            PREFERENCES,
            MORE,
            START,
            FOLDER,
            CONTINUE,
            SKIP_FILE,
            RETRY_MEDIA,
            RECENT_HOME,
            DEMO,
            WIPE,
            OFFSET_MINUS,
            OFFSET_PLUS,
            STOP_COMPARE,
            REJOIN_LIVE,
            VOL,
            CLOCK,
            PREV,
            BACK,
            PLAY,
            FORWARD,
            NEXT,
            REPEAT,
            AUDIO,
            SUB,
            SPEED,
            FULL,
            SLEEP_BADGE,
        ];
        let usable = |c: HWND| !c.is_null() && IsWindowVisible(c) != 0 && IsWindowEnabled(c) != 0;
        let mut order: Vec<HWND> = ORDER
            .iter()
            .map(|&id| self.ctrl(id))
            .filter(|&c| usable(c))
            .collect();
        let first = GetNextDlgTabItem(self.hwnd, null_mut(), 0);
        let mut at = first;
        for _ in 0..256 {
            if at.is_null() {
                break;
            }
            if usable(at) && !order.contains(&at) {
                order.push(at);
            }
            at = GetNextDlgTabItem(self.hwnd, at, 0);
            if at == first {
                break;
            }
        }
        order
    }
    fn speed_step(&mut self, faster: bool) {
        // At either end, still say where speed is.
        let v = crate::hold::step(self.state.speed, faster).unwrap_or(self.state.speed);
        self.hold_speed = None;
        self.set("speed", &v.to_string());
        // A second quick press steps on from here, before the engine replies.
        self.state.speed = v;
        self.notify(format!("Speed {}", crate::hold::speed_label(v)));
    }
    /// Ctrl+V opens a copied file, path or web address, as on Linux.
    fn paste(&mut self) {
        match unsafe { session::pasted(self.hwnd) } {
            Some(session::Pasted::Files(files)) => self.scan(files, false, false),
            Some(session::Pasted::Text(text)) => {
                let path = PathBuf::from(&text);
                if path.is_absolute() {
                    self.scan(vec![path], false, false);
                } else if let Ok(url) = crate::media::StreamUrl::parse(&text) {
                    if self.dead {
                        self.notify("Playback engine unavailable. Restart Fio.");
                    } else {
                        self.open_stream(url);
                    }
                } else {
                    self.notify("Copy a file or a web address first, then paste it.");
                }
            }
            None => self.notify("Nothing to open on the clipboard."),
        }
    }
    unsafe fn key(&mut self, k: u16, alt: bool, h: HWND, key_data: isize) -> bool {
        // AltGr arrives as Ctrl+Alt. It types characters, never a shortcut.
        let altgr = down(VK_CONTROL) && down(VK_MENU);
        let ctrl = down(VK_CONTROL) && !altgr;
        let shift = down(VK_SHIFT);
        if self.closing {
            return false;
        }
        let id = GetDlgCtrlID(h) as usize;
        if self.tool_contains(h) {
            return self.tool_key(k, alt, h, id, shift, ctrl);
        }
        if !alt && (k == VK_APPS || (shift && k == VK_F10)) {
            self.hud_reveal(false);
            self.popup(CONTEXT_MENU);
            return true;
        }
        if alt {
            if k == VK_RETURN {
                if key_data & (1 << 30) == 0 {
                    self.fullscreen();
                }
                return true;
            }
            if k == b'M' as u16 {
                self.action(MORE);
                return true;
            }
            if k == b'T' as u16 && self.timeline_enabled() {
                self.hud_reveal(false);
                self.action(TIMELINE_MENU);
                return true;
            }
            return false;
        }
        if k == VK_F6 && self.drawer != Drawer::None && !self.tool.hwnd.is_null() {
            // Into the open tool; F6 there comes back.
            SetForegroundWindow(self.tool.hwnd);
            let first = self
                .drawer
                .tab()
                .iter()
                .map(|&id| self.ctrl(id))
                .find(|&c| !c.is_null() && IsWindowVisible(c) != 0 && IsWindowEnabled(c) != 0);
            SetFocus(first.unwrap_or(self.tool.hwnd));
            return true;
        }
        if k == VK_TAB {
            self.hud_reveal(true);
            // Visual order, left to right and top to bottom; z-order (what
            // GetNextDlgTabItem follows) changes when the HUD is raised.
            let order = self.tab_order();
            let next = match order.iter().position(|&c| c == h) {
                Some(i) if shift => order[(i + order.len() - 1) % order.len()],
                Some(i) => order[(i + 1) % order.len()],
                None if shift => order.last().copied().unwrap_or(null_mut()),
                None => order.first().copied().unwrap_or(null_mut()),
            };
            if !next.is_null() {
                SetFocus(next);
            }
            return true;
        }
        // Held a little too long, one press must not leave fullscreen, close
        // the panel and end the comparison, or flip fullscreen back.
        if matches!(k, VK_ESCAPE | VK_RETURN) && key_data & (1 << 30) != 0 {
            return true;
        }
        if k == VK_ESCAPE {
            self.preview_cancel(false);
            if self.drag.take().is_some() {
                ReleaseCapture();
                self.footer();
            } else if self.full.is_some() {
                self.fullscreen();
            } else if self.loading && self.stream.is_some() {
                self.stop_stream();
            } else if self.job.take().is_some() {
                self.layout();
                self.notify("Scan cancelled");
            } else if self.drawer != Drawer::None {
                // Unsaved scene-marker edits ask first, as the close button does.
                if self.drawer != Drawer::Scenes || self.scene_can_leave() {
                    self.close_tool(false);
                }
            } else if self.compare.is_some() {
                self.end_compare();
            } else {
                SetFocus(self.hwnd);
            }
            return true;
        }
        if k == VK_RETURN {
            match id {
                SEARCH => self.queue_enter(),
                TIME => self.action(JUMP),
                ENTRY => self.action(NOTE),
                URL_FIELD => self.action(CONNECT_STREAM),
                LIST | NOTES => self.action(id),
                x if (OPEN..=LAST_BUTTON).contains(&x) || x == SLEEP_BADGE => self.action(id),
                _ => self.fullscreen(),
            }
            return true;
        }
        if ctrl && k == VK_OEM_COMMA {
            self.action(PREFERENCES);
            return true;
        }
        if ctrl && k == b'U' as u16 {
            self.action(OPEN_STREAM);
            return true;
        }
        if matches!(id, SEARCH | TIME | ENTRY | URL_FIELD) {
            return false;
        }
        if matches!(id, LIST | NOTES) {
            if k == VK_DELETE {
                self.action(if id == LIST { REMOVE } else { NOTES_DEL });
                return true;
            }
            if matches!(k, VK_HOME | VK_END | VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT) {
                return false;
            }
        }
        if matches!(
            k,
            VK_SPACE | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_PRIOR | VK_NEXT
        ) || matches!(k, 0x52 | 0x4d)
        {
            self.hud_reveal(false);
        }
        // Space presses a button reached by keyboard. After a mouse click the
        // button keeps focus without a ring; Space then means play/pause.
        if k == VK_SPACE
            && ((OPEN..=LAST_BUTTON).contains(&id) || id == SLEEP_BADGE)
            && GetPropW(h, w!("FioPointer")).is_null()
        {
            return false;
        }
        if altgr {
            // German and many other keyboards type [ and ] this way.
            for (sign, faster) in [(b'[', false), (b']', true)] {
                let typed = VkKeyScanW(u16::from(sign));
                if typed >> 8 == 6 && k == (typed & 0xff) as u16 {
                    self.speed_step(faster);
                    return true;
                }
            }
            return false;
        }
        let c = char::from_u32(k as u32).unwrap_or_default();
        if ctrl && matches!(k, VK_LEFT | VK_RIGHT) {
            // Previous or next subtitle line, like many desktop players.
            let motion = self.loaded && !self.info.still;
            if motion && self.info.subs.iter().any(|s| s.selected) {
                self.cmd(&["sub-seek", if k == VK_LEFT { "-1" } else { "1" }]);
            } else if motion {
                self.notify("Turn on subtitles to jump between lines");
            }
            return true;
        }
        if ctrl && matches!(k, VK_OEM_4 | VK_OEM_6) {
            // Ctrl+[ / Ctrl+]: subtitles 100 ms earlier or later.
            self.action(if k == VK_OEM_6 { DELAY_UP } else { DELAY_DOWN });
            return true;
        }
        if ctrl {
            let action = match c {
                'O' if shift => OPEN_FOLDER,
                'O' => OPEN,
                'L' => ADD,
                'J' => CHAPTERS,
                'F' => SUB_SEARCH,
                'I' => SCOPES_WINDOW,
                'B' => BOOKMARK_ADD,
                'K' => BOOKMARKS_MENU,
                'S' => SCREENSHOT,
                'C' => COPY_FRAME,
                'V' => {
                    if key_data & (1 << 30) == 0 {
                        self.paste();
                    }
                    return true;
                }
                '0' => TL_RESET,
                'Q' => {
                    // Close Fio, as Ctrl+Q does on Linux and in other players.
                    PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                    return true;
                }
                _ => return false,
            };
            self.action(action);
            return true;
        }
        // WM_KEYDOWN bit 30 marks a repeat, not a new H press.
        // Keep this below editable controls and Ctrl shortcut routing.
        // Held down, these would switch on and off many times a second.
        if key_data & (1 << 30) != 0
            && (matches!(c, 'H' | 'F' | 'M' | 'R' | 'L' | 'Q' | 'W')
                || matches!(k, VK_SPACE | VK_F11))
        {
            return true;
        }
        // "?" sits on another key on German, French and other keyboards.
        // Frame Lab keeps Shift with + and - for whole frames.
        let help = VkKeyScanW(u16::from(b'?'));
        if shift
            && help >> 8 == 1
            && k == (help & 0xff) as u16
            && !(self.compare.is_some() && matches!(k, VK_OEM_PLUS | VK_OEM_MINUS))
        {
            self.action(HELP);
            return true;
        }
        match k {
            VK_LEFT | VK_RIGHT if shift && self.wiping() => {
                self.move_seam(self.seam() + if k == VK_LEFT { -8 } else { 8 })
            }
            VK_LEFT | VK_RIGHT => {
                let step = match (shift, self.settings.long_seek) {
                    (true, _) => 30.,
                    (false, true) => 10.,
                    (false, false) => 5.,
                };
                self.seek_by(step * if k == VK_RIGHT { 1. } else { -1. })
            }
            VK_UP => self.volume_to(self.state.volume + 5.),
            VK_DOWN => self.volume_to(self.state.volume - 5.),
            VK_OEM_COMMA => self.action(BACK),
            VK_OEM_PERIOD => self.action(FORWARD),
            VK_PRIOR | VK_NEXT if shift => self.chapter_step(k == VK_NEXT),
            VK_PRIOR => self.action(PREV),
            VK_NEXT => self.action(NEXT),
            VK_SPACE => self.action(PLAY),
            VK_HOME => self.action(GO_START),
            VK_F11 => self.action(FULL),
            VK_OEM_4 | VK_OEM_6 => self.speed_step(k == VK_OEM_6),
            VK_OEM_MINUS | VK_SUBTRACT if shift && self.compare.is_some() => self.pair_frame(-1.),
            VK_OEM_PLUS | VK_ADD if shift && self.compare.is_some() => self.pair_frame(1.),
            VK_OEM_MINUS | VK_SUBTRACT => self.action(OFFSET_MINUS),
            VK_OEM_PLUS | VK_ADD => self.action(OFFSET_PLUS),
            VK_OEM_2 | VK_F1 => self.action(HELP),
            hold_speed::KEY if !shift => self.hold_start(key_data & (1 << 30) != 0),
            0x31..=0x39 if !shift => self.seek_tenth((k - 0x30) as u8),
            _ => self.action(match c {
                'L' => LAB,
                'F' => FULL,
                'Q' => QUEUE,
                'N' => AUTOFOCUS,
                'G' => GO_TO_TIME,
                'M' => VOL,
                'S' => SUB,
                'H' => TOGGLE_CAPTIONS,
                'A' => AUDIO,
                'B' => COMPARE,
                'W' => WIPE,
                'I' => DETAILS,
                'P' => PICTURE_WINDOW,
                'V' => SOUND_WINDOW,
                'X' => FRAME_WINDOW,
                'C' => CROP_WINDOW,
                'Z' => SLEEP_MENU,
                'R' => LOOP,
                '0' => RESET_ZOOM,
                _ => return false,
            }),
        }
        true
    }
    unsafe fn input(&mut self, msg: u32, w: usize, l: isize) {
        let mut pt = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        if matches!(msg, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
            ScreenToClient(self.hwnd, &mut pt);
        }
        let (x, y) = (dp(pt.x, self.dpi), dp(pt.y, self.dpi));
        if msg == WM_MOUSEMOVE {
            self.hud_pointer(x, y);
            if self.drawer == Drawer::Scopes {
                self.scope_pointer(pt);
            }
        } else if matches!(
            msg,
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP
        ) {
            self.hud_reveal(false);
        }
        let (vx, vy, vw) = self.volume();
        let (left, top, view, height) = if self.compare.is_some() {
            let (view, top, height) = self.view();
            (0, top, view, height)
        } else {
            self.picture_frame()
        };
        let on_hud = self.hud_contains(x, y);
        let cinema =
            self.loaded && !on_hud && x >= left && x < left + view && y >= top && y < top + height;
        let controls = self.full.is_none() || on_hud;
        let time = self.timeline_hit(x, y);
        let volume = controls && x >= vx - 7 && x <= vx + vw + 7 && (y - vy).abs() <= 16;
        let t = self.timeline_at(x);
        match msg {
            WM_MOUSEWHEEL if time => {
                let dir = (w >> 16) as i16 as f64 / 120.;
                self.timeline_wheel(x, dir, down(VK_SHIFT) || w & MK_SHIFT as usize != 0);
            }
            WM_MOUSEHWHEEL if time => {
                let dir = (w >> 16) as i16 as f64 / 120.;
                self.timeline_wheel(x, -dir, true);
            }
            WM_MBUTTONUP if time => self.timeline_reset(),
            WM_MOUSEWHEEL => {
                let dir = (w >> 16) as i16 as f64 / 120.;
                if down(VK_CONTROL) || w & MK_CONTROL as usize != 0 {
                    if cinema {
                        self.zoom(dir * 0.25, x, y);
                    }
                } else {
                    // Gather fractions of a notch; a turn back starts over.
                    if self.wheel_volume * dir < 0. {
                        self.wheel_volume = 0.;
                    }
                    self.wheel_volume += dir * 3.;
                    let step = self.wheel_volume.trunc();
                    if step != 0. {
                        self.wheel_volume -= step;
                        self.volume_to(self.state.volume + step);
                    }
                }
            }
            WM_LBUTTONDBLCLK if cinema => {
                // Undo the first click's pause toggle, if it made one (at the
                // end of a file it restarted playback instead).
                if std::mem::take(&mut self.click_toggled)
                    && self.compare.is_none()
                    && self.state.zoom <= 0.
                    && !self.info.still
                {
                    self.cmd(&["cycle", "pause"]);
                }
                self.fullscreen();
            }
            // Off the picture, a quick second press is an ordinary one.
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.preview_cancel(false);
                SetFocus(self.hwnd);
                if time {
                    self.drag = Some(Drag::Time(t));
                    self.last_scrub = None;
                    self.footer();
                } else if volume {
                    self.drag = Some(Drag::Volume);
                    self.volume_to(presentation::volume_at(x - vx, vw));
                } else if cinema
                    && self.wiping()
                    && ((x - self.seam()).abs() < 14 || self.state.zoom <= 0.)
                {
                    self.drag = Some(Drag::Divider);
                    self.move_seam(x);
                } else if cinema && self.state.zoom > 0. {
                    self.drag = Some(Drag::Pan(x, y, self.pan.0, self.pan.1));
                } else if cinema && self.compare.is_none() && !self.info.still {
                    self.click_toggled = false;
                    self.action(PLAY);
                }
                if self.drag.is_some() {
                    SetCapture(self.hwnd);
                }
            }
            WM_MOUSEMOVE => match self.drag {
                Some(Drag::Divider) => self.move_seam(x),
                Some(Drag::Time(_)) => {
                    self.drag = Some(Drag::Time(t));
                    // A paused review must not replace the selected frame with
                    // an approximate keyframe. Release commits the exact seek;
                    // Escape leaves the paused frame unchanged.
                    if !self.state.paused
                        && self
                            .last_scrub
                            .is_none_or(|a| a.elapsed() > Duration::from_millis(85))
                    {
                        self.cmd(&["seek", &t.to_string(), "absolute+keyframes"]);
                        self.last_scrub = Some(Instant::now());
                    }
                    // The clock shows the drag target, also while paused.
                    self.sync_labels();
                    self.footer();
                }
                Some(Drag::Volume) => self.volume_to(presentation::volume_at(x - vx, vw)),
                Some(Drag::Pan(ox, oy, px, py)) => {
                    let z = 2f64.powf(self.state.zoom);
                    self.pan_to(
                        px + (x - ox) as f64 / (view.max(1) as f64 * z),
                        py + (y - oy) as f64 / (height.max(1) as f64 * z),
                    );
                }
                None => {
                    if cinema && self.wiping() && (x - self.seam()).abs() < 14 {
                        SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                    } else if time || volume {
                        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                    }
                    if time && self.hover.is_none() {
                        // A posted mouse message can arrive after the mouse
                        // has already left. Don't arm a leave watcher for an
                        // unrelated desktop position.
                        let mut cursor = POINT::default();
                        let mut bounds = RECT::default();
                        let in_client = GetCursorPos(&mut cursor) != 0
                            && ScreenToClient(self.hwnd, &mut cursor) != 0
                            && GetClientRect(self.hwnd, &mut bounds) != 0
                            && PtInRect(&bounds, cursor) != 0;
                        if in_client {
                            let mut track = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                                dwFlags: TME_LEAVE,
                                hwndTrack: self.hwnd,
                                dwHoverTime: 0,
                            };
                            TrackMouseEvent(&mut track);
                        }
                    }
                    if time {
                        self.preview_hover(x, t);
                    } else {
                        self.preview_cancel(false);
                    }
                    let hover = time.then_some(t);
                    if self.hover != hover {
                        self.hover = hover;
                        self.footer();
                    }
                }
            },
            WM_LBUTTONUP => {
                if let Some(d) = self.drag.take() {
                    match d {
                        Drag::Time(_) => self.seek(t),
                        // WM_MOUSEMOVE can be coalesced while the video surfaces
                        // repaint. The mouse-up coordinate is authoritative.
                        Drag::Divider => self.move_seam(x),
                        Drag::Volume => self.volume_to(presentation::volume_at(x - vx, vw)),
                        Drag::Pan(..) => {}
                    }
                    ReleaseCapture();
                    self.footer();
                }
            }
            WM_MOUSELEAVE => {
                if self.drawer == Drawer::Scopes {
                    self.hide_readout();
                }
                self.preview_cancel(false);
                self.hover = None;
                self.footer();
            }
            WM_CAPTURECHANGED => {
                self.drag = None;
                self.footer();
            }

            _ => {}
        }
    }
}
unsafe fn pick(hwnd: HWND, id: usize) {
    let mode = match id {
        FOLDER | OPEN_FOLDER => Pick::Folder,
        ADD_CAPTION => Pick::Caption,
        ADD_AUDIO => Pick::Audio,
        COMPARE => Pick::Comparison,
        LOAD_QUEUE => Pick::Queue,
        SCENE_IMPORT => Pick::SceneMarkers,
        AUTOSUB_CLI => Pick::WhisperProgram,
        AUTOSUB_MODEL => Pick::WhisperModel,
        EXPORT_SRT => Pick::ExportSrt,
        _ => Pick::Media,
    };
    let (parent, generation) =
        inspect(|a| (a.modal_owner(id), a.source_generation)).unwrap_or((hwnd, 0));
    let result = dialog::pick(parent as _, mode);
    mutate(|app| match result {
        Ok(files) if files.is_empty() => {}
        Ok(_)
            if matches!(
                id,
                ADD_CAPTION
                    | ADD_AUDIO
                    | COMPARE
                    | SCENE_IMPORT
                    | AUTOSUB_CLI
                    | AUTOSUB_MODEL
                    | EXPORT_SRT
            ) && generation != app.source_generation =>
        {
            app.notify("The playing file changed. Choose again for the current file.");
        }
        Ok(files) if id == COMPARE => app.begin_compare(files[0].clone()),
        Ok(files) if id == SCENE_IMPORT => app.load_scene_ranges(&files[0]),
        Ok(files) if id == EXPORT_SRT => app.autosub_export(&files[0]),
        Ok(files) if matches!(id, AUTOSUB_CLI | AUTOSUB_MODEL) => app.autosub_chose(id, &files[0]),
        Ok(files) if matches!(id, ADD_CAPTION | ADD_AUDIO) => {
            app.open_sidecar(&files[0], id == ADD_AUDIO)
        }
        Ok(files) => app.scan(files, id == ADD, false),
        Err(e) => app.notify(e.to_string()),
    });
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    if msg >= 0xc000 && inspect(|a| a.taskbar_created == msg).unwrap_or(false) {
        mutate(App::refresh_thumbnail_toolbar);
        return 0;
    }
    match msg {
        windows_transport::MEDIA_COMMAND => {
            if let Some(action) = windows_transport::Action::from_message(w) {
                mutate(|a| {
                    use windows_transport::Action::{Next, Previous};
                    // While the next file opens, the media session still
                    // sends the last one's number; skipping on is meant
                    // whatever is playing.
                    let skip = matches!(action, Next | Previous);
                    if (skip || a.source_generation == l as u64) && a.native_transport.active() {
                        a.windows_transport_action(action);
                    }
                });
            }
            return 0;
        }
        windows_transport::MEDIA_SEEK => {
            mutate(|a| {
                if a.source_generation == l as u64
                    && a.native_transport.active()
                    && a.timeline_enabled()
                {
                    a.seek(w as f64 / 1000.);
                }
            });
            return 0;
        }
        WM_APPCOMMAND => {
            // The mouse's back and forward buttons, as on Linux.
            let step = match (l >> 16) as u16 & 0x0fff {
                1 => Some(PREV),
                2 => Some(NEXT),
                _ => None,
            };
            if let Some(id) = step
                && mutate(|a| a.action(id)).is_some()
            {
                return 1;
            }
            if let Some(action) = windows_transport::Action::from_app_command(l)
                && mutate(|a| !a.native_transport.active() && a.windows_transport_action(action))
                    .unwrap_or(false)
            {
                return 1;
            }
        }
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR if l as u16 == HTCLIENT as u16 => {
            if inspect(|a| a.full.is_some() && !a.hud_open()).unwrap_or(false) {
                SetCursor(null_mut());
                return 1;
            }
        }
        WM_ACTIVATEAPP if w == 0 => {
            mutate(|a| {
                // D released in another app never reaches this thread's key
                // state, so leaving Fio ends hold-for-2x.
                a.hold_end();
                a.preview_cancel(false);
                if !popup::tracking() {
                    a.hud_hide();
                }
            });
        }
        WM_MOVE | WM_CANCELMODE => {
            mutate(|a| {
                a.preview_cancel(false);
                if msg == WM_MOVE {
                    a.hide_readout();
                    a.sync_decode_view();
                    a.follow_player();
                }
            });
            if msg == WM_MOVE && GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_POPUP != 0 {
                PostMessageW(hwnd, MODE_SYNC, 0, 0);
            }
        }
        WM_DISPLAYCHANGE => {
            PostMessageW(hwnd, MODE_SYNC, 0, 0);
        }
        WM_ENTERSIZEMOVE => {
            mutate(|a| {
                a.preview_cancel(false);
                a.suspend_scopes();
                a.moving = true;
            });
        }
        WM_EXITSIZEMOVE => {
            mutate(|a| {
                a.moving = false;
                a.sync_mode();
                a.sync_labels();
                a.footer();
            });
            PostMessageW(hwnd, MODE_SYNC, 0, 0);
        }
        WM_RBUTTONUP => {
            let mut pt = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            let menu = inspect(|a| {
                if a.timeline_hit(dp(pt.x, a.dpi), dp(pt.y, a.dpi)) {
                    TIMELINE_MENU
                } else {
                    CONTEXT_MENU
                }
            })
            .unwrap_or(CONTEXT_MENU);
            ClientToScreen(hwnd, &mut pt);
            let packed = (u32::from(pt.x as u16) | (u32::from(pt.y as u16) << 16)) as isize;
            PostMessageW(hwnd, POPUP, menu, packed);
            return 0;
        }
        WM_CONTEXTMENU => {
            PostMessageW(hwnd, POPUP, CONTEXT_MENU, l);
            return 0;
        }
        POPUP => {
            mutate(|a| a.preview_cancel(false));
            popup::show(
                hwnd,
                w,
                (l != -1).then_some(POINT {
                    x: l as i16 as i32,
                    y: (l >> 16) as i16 as i32,
                }),
            );
            return 0;
        }
        intro_scan::READY => {
            // App may be borrowed by a nested message loop; try again.
            if mutate(App::intro_ready).is_none() {
                PostMessageW(hwnd, intro_scan::READY, w, l);
            }
            return 0;
        }
        autosub_ui::READY => {
            // App may be borrowed by a nested message loop; try again.
            if mutate(App::autosub_ready).is_none() {
                PostMessageW(hwnd, autosub_ui::READY, w, l);
            }
            return 0;
        }
        cue_search::READY => {
            if mutate(App::cue_loaded).is_none() {
                PostMessageW(hwnd, cue_search::READY, 0, 0);
            }
            return 0;
        }
        pq_ui::READY => {
            // App may be borrowed by a nested message loop; try again.
            if mutate(App::hdr_ready).is_none() {
                PostMessageW(hwnd, pq_ui::READY, w, l);
            }
            return 0;
        }
        MODE_SYNC => {
            mutate(|a| {
                a.failed_leaves_fullscreen();
                a.sync_fullscreen_monitor();
                a.sync_mode();
            });
            return 0;
        }
        UPDATE_DONE => {
            let done = mutate(|a| {
                let Some(result) = a.update_task.as_ref().and_then(|job| job.try_recv().ok())
                else {
                    if let Some(status) = &a.update_progress {
                        use std::sync::atomic::Ordering::Relaxed;
                        if !status.cancelled.load(Relaxed) {
                            a.update_message = format!(
                                "Downloading the verified installer… {}%",
                                status.percent.load(Relaxed)
                            );
                            if a.drawer == Drawer::Updates {
                                a.layout_tool();
                            }
                        }
                    }
                    return;
                };
                a.update_task = None;
                let cancelled = a.update_progress.take().is_some_and(|status| {
                    status.cancelled.load(std::sync::atomic::Ordering::Relaxed)
                });
                if a.closing {
                    return;
                }
                if cancelled && matches!(result, UpdateReply::Downloaded(_)) {
                    // An installer may finish verification just after Cancel.
                    // Dropping this late result discards only our staged payload.
                    a.update_message = "Download canceled. Nothing was installed.".into();
                    if a.drawer == Drawer::Updates {
                        a.layout_tool();
                    }
                    return;
                }
                use crate::update::{self, Check};
                match result {
                    UpdateReply::Checked(Ok(Check::Signed(Some(offer)))) => {
                        if offer.channel != a.settings.update_channel {
                            return;
                        }
                        a.update_message = if offer.switch_track {
                            format!(
                                "{} {} installs beside your current {} build. {}",
                                offer.channel.label(),
                                offer.version,
                                crate::update::Channel::installed().label(),
                                offer.notes
                            )
                        } else {
                            format!("Fio {} is available. {}", offer.version, offer.notes)
                        };
                        a.update_offer = Some(*offer);
                    }
                    UpdateReply::Checked(Ok(Check::Public(update::public::Status::Available(
                        page,
                    )))) => {
                        if page.channel != a.settings.update_channel {
                            return;
                        }
                        a.update_message = if page.switch_track {
                            format!(
                                "{} {} is available. It is a separate track. Open GitHub to review it.",
                                page.channel.label(),
                                page.version
                            )
                        } else {
                            format!(
                                "Fio {} is available on GitHub. Fio has no verified install offer for it.",
                                page.version
                            )
                        };
                        a.update_page = Some(*page);
                    }
                    UpdateReply::Checked(Ok(Check::Public(
                        update::public::Status::NotPublished,
                    ))) => {
                        a.update_message = format!(
                            "No {} Windows build is published yet.",
                            a.settings.update_channel.label()
                        );
                    }
                    UpdateReply::Checked(Ok(
                        Check::Signed(None) | Check::Public(update::public::Status::Current),
                    )) => {
                        a.update_message = format!(
                            "No newer {} build on GitHub.",
                            a.settings.update_channel.label()
                        );
                    }
                    UpdateReply::Checked(Err(problem)) | UpdateReply::Downloaded(Err(problem)) => {
                        a.update_message = problem.into();
                    }
                    UpdateReply::Downloaded(Ok(installer)) => {
                        a.update_message = format!(
                            "Fio {} is ready. Install opens Windows Setup and closes Fio.",
                            installer.version()
                        );
                        a.update_ready = Some(*installer);
                    }
                }
                if a.drawer == Drawer::Updates {
                    a.layout_tool();
                } else {
                    a.notify("Update status is ready. Open More → Check for updates….");
                }
            });
            if done.is_none() {
                PostMessageW(hwnd, UPDATE_DONE, w, l);
            }
            return 0;
        }
        WM_GETMINMAXINFO => {
            let m = &mut *(l as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let mini = !GetPropW(hwnd, w!("FioMini")).is_null();
            m.ptMinTrackSize = POINT {
                x: px(if mini { 438 } else { 664 }, dpi),
                y: px(if mini { 249 } else { 520 }, dpi),
            };
            return 0;
        }
        WM_SIZE if w == SIZE_MINIMIZED as usize => {
            mutate(App::pause_for_minimize);
            mutate(App::suspend_scopes);
            mutate(App::hdr_cancel);
            mutate(App::scope_tick);
            mutate(App::sync_decode_view);
            mutate(App::preview_forget_window);
        }
        WM_SIZE => {
            mutate(App::resume_after_minimize);
            if mutate(|a| {
                a.preview_cancel(false);
                a.layout();
                a.scope_tick();
                a.follow_player();
            })
            .is_none()
            {
                PostMessageW(hwnd, REPAINT, 0, 0);
            }
            PostMessageW(hwnd, MODE_SYNC, 0, 0);
            return 0;
        }
        WM_DPICHANGED => {
            mutate(App::suspend_scopes);
            mutate(App::preview_forget_window);
            if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_POPUP != 0 {
                // The suggested DPI-scaled window rect is for a normal
                // window. A fullscreen popup instead tracks monitor pixels.
                PostMessageW(hwnd, MODE_SYNC, 0, 0);
                PostMessageW(hwnd, REPAINT, 0, 0);
                return 0;
            }
            let r = &*(l as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            PostMessageW(hwnd, REPAINT, 0, 0);
            return 0;
        }
        REPAINT => {
            // Also after Fio resized itself (fullscreen, compact audio),
            // when the size message found the app busy.
            mutate(|a| {
                a.layout();
                a.follow_player();
            });
            return 0;
        }
        WM_MEASUREITEM => {
            let m = &mut *(l as *mut MEASUREITEMSTRUCT);
            if m.CtlType == ODT_MENU && popup::measure(m) {
                return 1;
            }
        }
        WM_CTLCOLORBTN => {
            let dc = w as HDC;
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, rgb(BG));
            SetBkColor(dc, rgb(BG));
            return brush as isize;
        }
        WM_DRAWITEM => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            if item.CtlType == ODT_BUTTON {
                draw_button(item);
            } else if item.CtlType == ODT_MENU {
                return isize::from(popup::draw(item));
            }
            return 1;
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let clip = ps.rcPaint;
            if inspect(|a| buffered(dc, a.dpi, clip, |p| a.paint(p, clip))).is_none() {
                FillRect(dc, &clip, GetStockObject(BLACK_BRUSH));
            }
            EndPaint(hwnd, &ps);
            return 0;
        }
        WM_PRINTCLIENT => {
            inspect(|a| {
                a.paint(
                    &Canvas {
                        dc: w as _,
                        dpi: a.dpi,
                    },
                    rect(a.dpi, 0, 0, a.w, a.h),
                )
            });
            return 0;
        }
        crate::scopes::READY => {
            mutate(App::scope_tick);
            return 0;
        }
        preview::READY => {
            // App may be borrowed by a nested message loop; try again.
            if mutate(App::preview_reply).is_none() {
                PostMessageW(hwnd, preview::READY, w, l);
            }
            return 0;
        }
        engine::WAKE => {
            if mutate(App::pump).is_none() {
                PostMessageW(hwnd, engine::WAKE, 0, 0);
            }
            return 0;
        }
        SEARCH_DONE => {
            // App may be borrowed by a nested message loop; try again.
            if mutate(App::finished).is_none() {
                PostMessageW(hwnd, SEARCH_DONE, w, l);
            }
            return 0;
        }
        PICK => {
            mutate(|a| a.preview_cancel(false));
            pick(hwnd, w);
            return 0;
        }
        WM_COMMAND => {
            let id = w & 0xffff;
            let notice = (w >> 16) as u32;
            if notice as usize == windows_transport::THUMB_CLICKED
                && let Some(action) = windows_transport::Action::from_thumb(id)
            {
                mutate(|a| {
                    a.windows_transport_action(action);
                });
                return 0;
            }
            let handled = mutate(|a| {
                if id == SEARCH && notice == EN_CHANGE {
                    let was_empty = a.queue.filtered.is_empty();
                    a.queue.filter(text(a.ctrl(SEARCH)));
                    a.refresh_queue(a.queue.current);
                    if was_empty != a.queue.filtered.is_empty() {
                        a.layout();
                    } else if a.drawer == Drawer::Queue {
                        a.layout_tool();
                    }
                } else if id == ENTRY && notice == EN_SETFOCUS && a.loaded {
                    a.pause_for_review();
                } else if id == ENTRY && notice == EN_CHANGE && a.loaded {
                    a.edit_note();
                } else if id == CUE_QUERY {
                    if notice == EN_CHANGE {
                        a.cue_filter();
                    }
                } else if id == CUE_ROWS {
                    if notice == LBN_DBLCLK {
                        a.cue_play_selected();
                    } else if notice == LBN_SELCHANGE && a.drawer == Drawer::Transcript {
                        a.layout_tool();
                    }
                } else if matches!(id, LIST | NOTES) {
                    if notice == LBN_DBLCLK {
                        a.action(id);
                    } else if id == LIST && notice == LBN_SELCHANGE && a.drawer == Drawer::Queue {
                        a.layout_tool();
                    }
                } else if notice == BN_CLICKED {
                    // Clicks on the fullscreen bar keep it open.
                    if a.hud_open() {
                        a.hud_reveal(false);
                    }
                    a.action(id);
                }
            });
            // Native accessibility/COM and other SendMessage callers may
            // re-enter during a resize. Preserve explicit commands instead
            // of dropping them while App is borrowed by that transaction.
            if handled.is_none()
                && id != 0
                && notice == BN_CLICKED
                && !matches!(
                    id,
                    SEARCH | ENTRY | TIME | LIST | NOTES | CUE_QUERY | CUE_ROWS
                )
            {
                PostMessageW(hwnd, WM_COMMAND, w, l);
            }
            return 0;
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEMOVE | WM_MOUSELEAVE
        | WM_CAPTURECHANGED | WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_MBUTTONUP => {
            let popup = mutate(|a| {
                a.input(msg, w, l);
                if msg == WM_MOUSEMOVE && a.drawer == Drawer::Scopes {
                    a.scope_popup()
                } else {
                    null_mut()
                }
            })
            .unwrap_or_default();
            // Paint only the small chip after releasing the app borrow.
            if !popup.is_null() {
                UpdateWindow(popup);
            }
            return 0;
        }
        WM_DROPFILES => {
            // The key state now: Explorer had the keyboard during the drag.
            let append = GetAsyncKeyState(VK_CONTROL as i32) < 0;
            lab_drop::handle(w as HDROP, false, append);
            return 0;
        }
        lab_drop::READY => {
            if mutate(App::finish_lab_drop).is_none() {
                PostMessageW(hwnd, lab_drop::READY, 0, 0);
            }
            return 0;
        }
        WM_TIMER => {
            if w == scopes_ui::TIMER {
                mutate(|a| {
                    a.hdr_tick();
                    a.scope_tick();
                });
                return 0;
            }
            if w == TIMER_HUD {
                mutate(App::hud_idle);
                return 0;
            }
            if w == hold_speed::TIMER {
                mutate(App::hold_tick);
                return 0;
            }
            KillTimer(hwnd, w);
            if w == preview::TIMER {
                mutate(App::preview_time);
            } else if w == sleep::TIMER {
                // A re-entrant borrow must not silently drop the one-shot timer.
                if mutate(App::sleep_tick).is_none() {
                    SetTimer(hwnd, sleep::TIMER, 50, None);
                }
            } else if w == TIMER_CLOSE {
                PostQuitMessage(2);
            } else if w == TIMER_NATIVE_TRANSPORT {
                let ran = mutate(|a| {
                    a.native_transport.ready = true;
                    a.sync_windows_transport();
                });
                if ran.is_none() {
                    SetTimer(hwnd, w, 50, None);
                }
            } else if w == ETIP {
                let ran = mutate(|a| {
                    a.toast = None;
                    a.partial(0, 0, a.w, 56);
                    if a.hud_open() {
                        InvalidateRect(a.hud.hwnd, null(), 0);
                    }
                    a.repaint_tool();
                });
                if ran.is_none() {
                    SetTimer(hwnd, ETIP, 50, None);
                }
            }
            return 0;
        }
        // Windows can end the process right after this message (shut down,
        // restart, sign out) without WM_CLOSE: keep the resume time and
        // preferences first.
        // Review notes live only in memory until exported. A restart for
        // updates or a sign-out would drop them, so write the same recovery
        // file that "Save" in the exit prompt writes, without blocking.
        WM_QUERYENDSESSION => {
            mutate(App::save_review_for_session_end);
            return 1;
        }
        WM_ENDSESSION if w != 0 => {
            mutate(App::checkpoint);
            return 0;
        }
        WM_CLOSE => {
            mutate(|a| {
                a.preview_cancel(false);
                a.request_close();
            });
            return 0;
        }
        WM_DESTROY => {
            RemovePropW(hwnd, w!("FioMini"));
            PostQuitMessage(0);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, w, l)
}
