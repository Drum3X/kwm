//! Runs the real compositor on the headless backend with real Wayland clients, drives it over
//! IPC and checks window geometry and the rendered pixels.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
};

use kwm_ipc::{Reply, Request, WindowInfo};

const KWM: &str = env!("CARGO_BIN_EXE_kwm");
const CLIENT: &str = env!("CARGO_BIN_EXE_kwm-test-client");
const CLEAR: [u8; 3] = [31, 31, 36];

struct Kwm {
    child: Child,
    dir: PathBuf,
    socket: PathBuf,
}

impl Kwm {
    fn start(name: &str, config: &str) -> Kwm {
        Kwm::start_with_env(name, config, &[])
    }

    fn start_with_env(name: &str, config: &str, env: &[(&str, &str)]) -> Kwm {
        Kwm::start_full(name, config, env, "1280x720")
    }

    /// `sizes` gives one screen per entry: "1280x720,1600x1200".
    fn start_full(name: &str, config: &str, env: &[(&str, &str)], sizes: &str) -> Kwm {
        let dir = std::env::temp_dir().join(format!("kwm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("cfg/kwm")).unwrap();
        std::fs::write(dir.join("cfg/kwm/config.toml"), config).unwrap();
        let child = Command::new(KWM)
            .args(["--backend", "headless", "--size", sizes])
            .env("XDG_RUNTIME_DIR", &dir)
            .env("XDG_CONFIG_HOME", dir.join("cfg"))
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .env(
                "RUST_LOG",
                std::env::var("KWM_TEST_LOG").unwrap_or("warn".into()),
            )
            .env("KWM_XWAYLAND_SATELLITE", "/nonexistent")
            .env_remove("XKB_DEFAULT_LAYOUT")
            .env_remove("XKB_DEFAULT_VARIANT")
            .env_remove("XKB_DEFAULT_OPTIONS")
            .envs(env.iter().copied())
            .spawn()
            .expect("start kwm");
        let socket = wait_for(Duration::from_secs(10), || {
            std::fs::read_dir(&dir)
                .ok()?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e == "sock"))
        })
        .expect("kwm did not open its IPC socket");
        Kwm { child, dir, socket }
    }

    fn send(&self, req: Request) -> Reply {
        kwm_ipc::send(&self.socket, &req).expect("IPC")
    }

    fn action(&self, action: &str) {
        let reply = self.send(Request::Action {
            action: action.into(),
        });
        assert_eq!(reply, Reply::Ok, "{action}");
    }

    fn windows(&self) -> Vec<WindowInfo> {
        match self.send(Request::Windows) {
            Reply::Windows { windows } => windows,
            other => panic!("unexpected reply {other:?}"),
        }
    }

    fn window(&self, app_id: &str) -> WindowInfo {
        self.windows()
            .into_iter()
            .find(|w| w.app_id.as_deref() == Some(app_id))
            .unwrap_or_else(|| panic!("no window {app_id}"))
    }

    /// Waits until the window exists and has taken the size and place the layout gave it.
    fn expect_geometry(&self, app_id: &str, want: (i32, i32, i32, i32)) {
        let got = || {
            self.windows()
                .into_iter()
                .find(|w| w.app_id.as_deref() == Some(app_id))
                .map(|w| (w.x, w.y, w.width, w.height))
        };
        if wait_for(Duration::from_secs(10), || {
            (got() == Some(want)).then_some(())
        })
        .is_none()
        {
            panic!("{app_id}: want {want:?}, got {:?}", got());
        }
    }

    fn key(&self, code: u32, pressed: bool) {
        assert_eq!(self.send(Request::Key { code, pressed }), Reply::Ok);
    }

    /// Presses the keys in order, then releases them in reverse.
    fn chord(&self, keys: &[u32]) {
        for k in keys {
            self.key(*k, true);
        }
        for k in keys.iter().rev() {
            self.key(*k, false);
        }
    }

    fn wait_for_window(&self, app_id: &str) {
        wait_for(Duration::from_secs(10), || {
            self.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(app_id))
                .then_some(())
        })
        .unwrap_or_else(|| panic!("{app_id} never appeared"));
    }

    fn spawn_client(&self, app_id: &str, color: &str) {
        self.action(&format!("spawn {CLIENT} --app-id {app_id} --color {color}"));
    }

    fn screenshot(&self) -> Image {
        self.screenshot_of(None)
    }

    fn screenshot_of(&self, output: Option<&str>) -> Image {
        let path = self.dir.join("shot.png");
        assert_eq!(
            self.send(Request::Screenshot {
                path: path.clone(),
                output: output.map(str::to_string),
            }),
            Reply::Ok
        );
        Image::read(&path)
    }

    /// Waits until a screenshot satisfies `ok`.
    fn wait_for(&self, ok: impl Fn(&Image) -> bool, what: &str) {
        if wait_for(Duration::from_secs(10), || {
            ok(&self.screenshot()).then_some(())
        })
        .is_none()
        {
            panic!("never saw {what}");
        }
    }

    /// Waits until the rendered output shows `want` at each point.
    fn wait_for_pixels(&self, want: &[((u32, u32), [u8; 3])]) {
        let ok = wait_for(Duration::from_secs(10), || {
            let img = self.screenshot();
            want.iter()
                .all(|(p, c)| close(img.rgb(p.0, p.1), *c))
                .then_some(())
        });
        if ok.is_none() {
            let img = self.screenshot();
            let got: Vec<_> = want.iter().map(|(p, _)| (p, img.rgb(p.0, p.1))).collect();
            panic!("pixels never matched; want {want:?}, got {got:?}");
        }
    }
}

impl Drop for Kwm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Image {
    width: u32,
    data: Vec<u8>,
}

impl Image {
    fn read(path: &Path) -> Image {
        let decoder =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        Image {
            width: info.width,
            data,
        }
    }

    fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }
}

fn wait_for<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if start.elapsed() > timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];

#[test]
fn scrolling_layout_end_to_end() {
    let kwm = Kwm::start("scroll", "");
    assert!(matches!(kwm.send(Request::Version), Reply::Version { .. }));

    for (id, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        kwm.spawn_client(id, color);
        wait_for(Duration::from_secs(10), || {
            kwm.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(id))
                .then_some(())
        })
        .unwrap_or_else(|| panic!("{id} never appeared"));
    }

    // 1280 wide, 8 px gaps, half-width columns: 628 px each. The newest window (blue) has
    // focus, so the view scrolls right and red is pushed out of view.
    kwm.expect_geometry("green", (8, 8, 628, 704));
    kwm.expect_geometry("blue", (644, 8, 628, 704));
    let red = kwm.window("red");
    assert!(kwm.window("blue").focused && !red.visible);
    kwm.wait_for_pixels(&[((320, 360), GREEN), ((960, 360), BLUE), ((640, 360), CLEAR)]);

    // Focus green and move it into red's column: red on top, green below, view back at 0.
    kwm.action("focus-left");
    kwm.action("consume-or-expel-left");
    kwm.expect_geometry("red", (8, 8, 628, 348));
    kwm.expect_geometry("green", (8, 364, 628, 348));
    assert!(kwm.window("green").focused);
    kwm.wait_for_pixels(&[((320, 180), RED), ((320, 540), GREEN), ((960, 360), BLUE)]);

    // Full width for the focused column, then close the focused window.
    kwm.action("toggle-full-width");
    kwm.expect_geometry("green", (8, 364, 1264, 348));
    kwm.action("close-window");
    wait_for(Duration::from_secs(10), || {
        (kwm.windows().len() == 2).then_some(())
    })
    .expect("green did not close");

    kwm.action("quit");
}

#[test]
fn bad_requests_get_errors() {
    let kwm = Kwm::start("errors", "");
    assert!(matches!(
        kwm.send(Request::Action {
            action: "fly-away".into()
        }),
        Reply::Error { .. }
    ));
    assert!(matches!(
        kwm.send(Request::Screenshot {
            path: "/nonexistent/dir/x.png".into(),
            output: None,
        }),
        Reply::Error { .. }
    ));
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

#[test]
fn popups_draw_over_neighbouring_windows() {
    let kwm = Kwm::start("popup", "");
    kwm.action(&format!(
        "spawn {CLIENT} --app-id left --color ff0000 --popup ffff00"
    ));
    kwm.expect_geometry("left", (8, 8, 628, 704));
    kwm.spawn_client("right", "0000ff");
    kwm.expect_geometry("right", (644, 8, 628, 704));

    // The popup hangs off the middle of left's right edge (x 636..836, y 360..460) and so
    // covers part of the right window, which was mapped later.
    kwm.wait_for_pixels(&[
        ((740, 410), [255, 255, 0]),
        ((900, 410), BLUE),
        ((320, 410), RED),
    ]);
}

#[test]
fn layouts_switch_live_and_keep_order() {
    let kwm = Kwm::start("layouts", "[layout]\nmaster_ratio = 0.5\n");
    for (id, color, x) in [
        ("red", "ff0000", 8),
        ("green", "00ff00", 644),
        ("blue", "0000ff", 644),
    ] {
        kwm.spawn_client(id, color);
        kwm.expect_geometry(id, (x, 8, 628, 704));
    }
    let order =
        |kwm: &Kwm| -> Vec<String> { kwm.windows().into_iter().filter_map(|w| w.app_id).collect() };
    assert_eq!(order(&kwm), ["red", "green", "blue"]);

    kwm.action("set-layout master");
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.expect_geometry("green", (644, 8, 628, 348));
    kwm.expect_geometry("blue", (644, 364, 628, 348));
    assert!(kwm.window("blue").focused);
    kwm.wait_for_pixels(&[((320, 360), RED), ((960, 180), GREEN), ((960, 540), BLUE)]);

    kwm.action("promote");
    kwm.expect_geometry("blue", (8, 8, 628, 704));
    assert_eq!(order(&kwm), ["blue", "red", "green"]);

    kwm.action("set-layout monocle");
    kwm.expect_geometry("blue", (8, 8, 1264, 704));
    let hidden: Vec<_> = kwm.windows().into_iter().filter(|w| !w.visible).collect();
    assert_eq!(hidden.len(), 2);
    kwm.wait_for_pixels(&[((100, 100), BLUE), ((1200, 650), BLUE)]);
    kwm.action("focus-right");
    kwm.wait_for_pixels(&[((100, 100), RED), ((1200, 650), RED)]);

    kwm.action("set-layout scrolling");
    assert_eq!(order(&kwm), ["blue", "red", "green"]);
    assert!(kwm.window("red").focused);
    // The scrolling layout kept its view; red is already in it, so nothing scrolls.
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.expect_geometry("green", (644, 8, 628, 704));
}

#[test]
fn bindings_work_from_the_keyboard_with_a_layout_toggle_option() {
    // The xkb option turns Shift into a layout switch while Alt is held; Alt+Shift bindings
    // must still fire.
    let kwm = Kwm::start_with_env(
        "keys",
        "mod_key = \"alt\"\n",
        &[
            ("XKB_DEFAULT_LAYOUT", "tr,us"),
            ("XKB_DEFAULT_OPTIONS", "grp:alt_shift_toggle"),
        ],
    );
    const ALT: u32 = 56;
    const SHIFT: u32 = 42;
    const KEY_H: u32 = 35;
    const KEY_S: u32 = 31;
    const KEY_T: u32 = 20;
    for (id, color) in [("red", "ff0000"), ("green", "00ff00")] {
        kwm.spawn_client(id, color);
        kwm.wait_for_window(id);
    }
    kwm.expect_geometry("green", (644, 8, 628, 704));

    kwm.chord(&[ALT, SHIFT, KEY_H]);
    kwm.expect_geometry("green", (8, 8, 628, 704));
    kwm.expect_geometry("red", (644, 8, 628, 704));

    kwm.chord(&[SHIFT, ALT, KEY_H]);
    kwm.chord(&[ALT, KEY_T]);
    // Master with the default ratio of 0.55.
    kwm.expect_geometry("green", (8, 8, 692, 704));
    kwm.expect_geometry("red", (708, 8, 564, 704));
    kwm.chord(&[ALT, KEY_S]);
    kwm.chord(&[ALT, KEY_H]);
    assert!(kwm.window("green").focused);
}

#[test]
fn dwindle_and_strip_with_real_clients() {
    let kwm = Kwm::start("dwindle", "[layout]\ndefault = \"dwindle\"\n");
    for (id, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        kwm.spawn_client(id, color);
        kwm.wait_for_window(id);
    }
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.expect_geometry("green", (644, 8, 628, 348));
    kwm.expect_geometry("blue", (644, 364, 628, 348));
    kwm.wait_for_pixels(&[((320, 360), RED), ((960, 180), GREEN), ((960, 540), BLUE)]);

    kwm.action("toggle-split");
    kwm.expect_geometry("green", (644, 8, 310, 704));
    kwm.expect_geometry("blue", (962, 8, 310, 704));

    // Half-height rows, scrolled down to the focused (newest) row.
    kwm.action("set-layout strip");
    kwm.expect_geometry("green", (8, 8, 1264, 348));
    kwm.expect_geometry("blue", (8, 364, 1264, 348));
    assert!(!kwm.window("red").visible);
    kwm.action("consume-or-expel-up");
    kwm.expect_geometry("green", (8, 364, 628, 348));
    kwm.expect_geometry("blue", (644, 364, 628, 348));
    kwm.wait_for_pixels(&[((640, 180), RED), ((320, 540), GREEN), ((960, 540), BLUE)]);
}

#[test]
fn workspaces_keep_their_windows_and_layouts() {
    const META: u32 = 125;
    const SHIFT: u32 = 42;
    const KEY_1: u32 = 2;
    const KEY_2: u32 = 3;
    let kwm = Kwm::start(
        "workspaces",
        "[workspaces]\ncount = 3\nlayouts = [\"scrolling\", \"master\"]\n",
    );
    kwm.spawn_client("red", "ff0000");
    kwm.wait_for_window("red");
    kwm.spawn_client("green", "00ff00");
    kwm.expect_geometry("green", (644, 8, 628, 704));

    kwm.chord(&[META, KEY_2]);
    kwm.wait_for_pixels(&[((320, 360), CLEAR), ((960, 360), CLEAR)]);
    let red = kwm.window("red");
    assert!(!red.visible && red.workspace == 1, "{red:?}");
    kwm.spawn_client("blue", "0000ff");
    kwm.expect_geometry("blue", (8, 8, 1264, 704));
    assert_eq!(kwm.window("blue").workspace, 2);
    kwm.wait_for_pixels(&[((320, 360), BLUE), ((960, 360), BLUE)]);

    kwm.chord(&[META, SHIFT, KEY_1]);
    kwm.wait_for_pixels(&[((640, 360), CLEAR)]);
    let Reply::Workspaces { workspaces } = kwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    let summary: Vec<_> = workspaces
        .iter()
        .map(|w| (w.number, w.layout.as_str(), w.windows.len(), w.active))
        .collect();
    assert_eq!(
        summary,
        vec![
            (1, "scrolling", 3, false),
            (2, "master", 0, true),
            (3, "scrolling", 0, false)
        ]
    );

    kwm.action("focus-workspace-previous");
    let blue = kwm.window("blue");
    assert!(
        blue.visible && blue.focused && blue.workspace == 1,
        "{blue:?}"
    );
    kwm.action("focus-workspace 9");
    assert!(kwm.window("blue").focused);
}

#[test]
fn floating_windows_rules_and_mouse() {
    const META: u32 = 125;
    const BTN_LEFT: u32 = 272;
    const BTN_RIGHT: u32 = 273;
    let kwm = Kwm::start(
        "floating",
        r#"
        [[rules]]
        app_id = "^calc$"
        floating = true
        width = 400
        height = 300

        [[rules]]
        app_id = "^picker$"
        floating = true

        [[rules]]
        app_id = "^mail$"
        workspace = 2
        "#,
    );
    let pointer = |x: f64, y: f64| {
        assert_eq!(kwm.send(Request::PointerMotion { x, y }), Reply::Ok);
    };
    let button = |button: u32, pressed: bool| {
        assert_eq!(
            kwm.send(Request::PointerButton { button, pressed }),
            Reply::Ok
        );
    };

    kwm.spawn_client("red", "ff0000");
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.spawn_client("calc", "0000ff");
    kwm.expect_geometry("calc", (440, 210, 400, 300));
    assert!(kwm.window("calc").floating);
    kwm.action(&format!(
        "spawn {CLIENT} --app-id fixed --color 00ff00 --fixed 320x240"
    ));
    kwm.expect_geometry("fixed", (480, 240, 320, 240));
    assert!(kwm.window("fixed").floating && kwm.window("fixed").focused);
    kwm.wait_for_pixels(&[((640, 360), GREEN), ((460, 230), BLUE), ((100, 360), RED)]);
    kwm.spawn_client("picker", "ffff00");
    kwm.expect_geometry("picker", (490, 260, 300, 200));
    kwm.spawn_client("mail", "ff00ff");
    kwm.wait_for_window("mail");
    let mail = kwm.window("mail");
    assert!(
        mail.workspace == 2 && !mail.visible && !mail.floating,
        "{mail:?}"
    );

    // Mod + left drag moves, Mod + right drag near a corner resizes from that corner.
    kwm.key(META, true);
    pointer(640.0, 360.0);
    button(BTN_LEFT, true);
    pointer(740.0, 410.0);
    button(BTN_LEFT, false);
    kwm.expect_geometry("picker", (590, 310, 300, 200));
    pointer(880.0, 500.0);
    button(BTN_RIGHT, true);
    pointer(930.0, 550.0);
    button(BTN_RIGHT, false);
    kwm.key(META, false);
    kwm.expect_geometry("picker", (590, 310, 350, 250));
    kwm.wait_for_pixels(&[((900, 520), [255, 255, 0])]);

    kwm.action("toggle-floating");
    kwm.expect_geometry("picker", (644, 8, 628, 704));
    assert!(!kwm.window("picker").floating);
    kwm.action("switch-focus-floating");
    assert!(kwm.window("fixed").focused);
}

#[test]
fn tiled_windows_swap_and_resize_with_the_mouse() {
    const META: u32 = 125;
    const BTN_LEFT: u32 = 272;
    const BTN_RIGHT: u32 = 273;
    let kwm = Kwm::start("tiled-mouse", "");
    let pointer = |x: f64, y: f64| {
        assert_eq!(kwm.send(Request::PointerMotion { x, y }), Reply::Ok);
    };
    let button = |button: u32, pressed: bool| {
        assert_eq!(
            kwm.send(Request::PointerButton { button, pressed }),
            Reply::Ok
        );
    };
    kwm.spawn_client("red", "ff0000");
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.spawn_client("green", "00ff00");
    kwm.expect_geometry("green", (644, 8, 628, 704));

    // While dragged, the window follows the pointer above the others.
    kwm.key(META, true);
    pointer(320.0, 360.0);
    button(BTN_LEFT, true);
    pointer(960.0, 380.0);
    kwm.expect_geometry("red", (648, 28, 628, 704));
    kwm.wait_for_pixels(&[((700, 360), RED)]);
    button(BTN_LEFT, false);
    kwm.expect_geometry("red", (644, 8, 628, 704));
    kwm.expect_geometry("green", (8, 8, 628, 704));
    assert!(kwm.window("red").focused);

    // Grabbed by its right half, green widens as the pointer moves right.
    pointer(600.0, 360.0);
    button(BTN_RIGHT, true);
    pointer(700.0, 360.0);
    button(BTN_RIGHT, false);
    kwm.key(META, false);
    let wide = wait_for(Duration::from_secs(10), || {
        let g = kwm.window("green");
        (g.width > 700).then_some(g)
    })
    .expect("green did not widen");
    assert!((725..=731).contains(&wide.width), "{wide:?}");
    assert!(kwm.window("green").focused);
}

#[test]
fn master_stack_heights_follow_the_mouse() {
    const META: u32 = 125;
    const BTN_RIGHT: u32 = 273;
    let kwm = Kwm::start("master-mouse", "[layout]\ndefault = \"master\"\n");
    for (id, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        kwm.spawn_client(id, color);
        kwm.wait_for_window(id);
    }
    kwm.expect_geometry("green", (708, 8, 564, 348));
    kwm.expect_geometry("blue", (708, 364, 564, 348));

    kwm.key(META, true);
    for req in [
        Request::PointerMotion {
            x: 1100.0,
            y: 300.0,
        },
        Request::PointerButton {
            button: BTN_RIGHT,
            pressed: true,
        },
        Request::PointerMotion {
            x: 1100.0,
            y: 400.0,
        },
        Request::PointerButton {
            button: BTN_RIGHT,
            pressed: false,
        },
    ] {
        assert_eq!(kwm.send(req), Reply::Ok);
    }
    kwm.key(META, false);
    kwm.expect_geometry("green", (708, 8, 564, 448));
    kwm.expect_geometry("blue", (708, 464, 564, 248));
    kwm.expect_geometry("red", (8, 8, 692, 704));
}

#[test]
fn undo_and_redo_from_the_keyboard() {
    const META: u32 = 125;
    const SHIFT: u32 = 42;
    const KEY_Z: u32 = 44;
    const BTN_LEFT: u32 = 272;
    let kwm = Kwm::start("undo", "");
    kwm.spawn_client("red", "ff0000");
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.spawn_client("green", "00ff00");
    kwm.expect_geometry("green", (644, 8, 628, 704));

    kwm.action("move-left");
    kwm.expect_geometry("green", (8, 8, 628, 704));
    kwm.chord(&[META, KEY_Z]);
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.expect_geometry("green", (644, 8, 628, 704));

    // A mouse swap is one step.
    kwm.key(META, true);
    for req in [
        Request::PointerMotion { x: 320.0, y: 360.0 },
        Request::PointerButton {
            button: BTN_LEFT,
            pressed: true,
        },
        Request::PointerMotion { x: 700.0, y: 360.0 },
        Request::PointerMotion { x: 960.0, y: 360.0 },
        Request::PointerButton {
            button: BTN_LEFT,
            pressed: false,
        },
    ] {
        assert_eq!(kwm.send(req), Reply::Ok);
    }
    kwm.key(META, false);
    kwm.expect_geometry("red", (644, 8, 628, 704));
    kwm.chord(&[META, KEY_Z]);
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.chord(&[META, SHIFT, KEY_Z]);
    kwm.expect_geometry("red", (644, 8, 628, 704));
    kwm.expect_geometry("green", (8, 8, 628, 704));
}

#[test]
fn windows_glide_to_their_places() {
    let kwm = Kwm::start("anim", "");
    kwm.spawn_client("red", "ff0000");
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.spawn_client("green", "00ff00");
    kwm.expect_geometry("green", (644, 8, 628, 704));
    kwm.wait_for_pixels(&[((320, 360), RED), ((960, 360), GREEN)]);

    // Slowed down a thousand times, every animation is caught at its start.
    std::fs::write(
        kwm.dir.join("cfg/kwm/config.toml"),
        "[animations]\nslowdown = 1000\n",
    )
    .unwrap();
    kwm.action("reload-config");
    kwm.action("move-left");
    kwm.expect_geometry("green", (8, 8, 628, 704));
    let shot = kwm.screenshot();
    assert!(
        close(shot.rgb(320, 360), RED),
        "red is still on the left while it moves"
    );
    assert!(close(shot.rgb(960, 360), GREEN));

    kwm.action("focus-workspace 2");
    let shot = kwm.screenshot();
    assert!(
        close(shot.rgb(320, 360), RED),
        "workspace 1 still fills the view"
    );

    kwm.spawn_client("blue", "0000ff");
    kwm.expect_geometry("blue", (8, 8, 628, 704));
    std::thread::sleep(Duration::from_millis(200));
    let shot = kwm.screenshot();
    assert!(!close(shot.rgb(320, 360), BLUE), "a new window fades in");
}

#[test]
fn closing_windows_and_animation_styles() {
    let kwm = Kwm::start("anim-styles", "");
    kwm.spawn_client("red", "ff0000");
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.spawn_client("green", "00ff00");
    kwm.expect_geometry("green", (644, 8, 628, 704));
    kwm.wait_for_pixels(&[((320, 360), RED), ((960, 360), GREEN)]);

    // Slowed down a thousand times, a closed window is still drawn from its last picture.
    std::fs::write(
        kwm.dir.join("cfg/kwm/config.toml"),
        "[animations]\nslowdown = 1000\n",
    )
    .unwrap();
    kwm.action("reload-config");
    kwm.action("close-window");
    wait_for(Duration::from_secs(10), || {
        kwm.windows()
            .iter()
            .all(|w| w.app_id.as_deref() != Some("green"))
            .then_some(())
    })
    .expect("green did not close");
    assert!(
        close(kwm.screenshot().rgb(960, 360), GREEN),
        "green fades out from its picture"
    );

    // A two second linear vertical slide, looked at part way: workspace 1 has moved up but
    // not sideways.
    std::fs::write(
        kwm.dir.join("cfg/kwm/config.toml"),
        "[animations.workspace_switch]\nstyle = \"slide-vertical\"\nduration_ms = 2000\ncurve = \"linear\"\n",
    )
    .unwrap();
    kwm.action("reload-config");
    kwm.action("focus-workspace 2");
    std::thread::sleep(Duration::from_millis(800));
    let shot = kwm.screenshot();
    assert!(
        close(shot.rgb(320, 100), RED),
        "red still covers the top, so it did not go sideways"
    );
    assert!(close(shot.rgb(320, 650), CLEAR), "red has moved up");
}

fn reddish([r, g, b]: [u8; 3]) -> bool {
    r > 100 && g < 80 && b < 80
}

fn greenish([r, g, b]: [u8; 3]) -> bool {
    g > 80 && r < 60 && b < 90
}

#[test]
fn config_reloads_by_itself_and_errors_show_on_screen() {
    let kwm = Kwm::start("hot-reload", "");
    let cfg = kwm.dir.join("cfg/kwm/config.toml");
    kwm.spawn_client("red", "ff0000");
    kwm.expect_geometry("red", (8, 8, 628, 704));

    // No reload command: kwm notices the file changed.
    std::fs::write(&cfg, "[layout]\nouter_gap = 40\n").unwrap();
    kwm.expect_geometry("red", (40, 40, 596, 640));
    kwm.wait_for(
        |shot| greenish(shot.rgb(640, 30)),
        "a green 'reloaded' banner",
    );

    // A broken file keeps the old settings and shows the error until it is fixed.
    std::fs::write(&cfg, "[layout]\nouter_gap = \"wide\"\n").unwrap();
    kwm.wait_for(|shot| reddish(shot.rgb(640, 30)), "a red error banner");
    assert_eq!(
        kwm.send(Request::Version),
        Reply::Version {
            version: env!("CARGO_PKG_VERSION").into()
        }
    );
    kwm.expect_geometry("red", (40, 40, 596, 640));
    std::thread::sleep(Duration::from_millis(3000));
    assert!(reddish(kwm.screenshot().rgb(640, 30)), "errors stay up");

    std::fs::write(&cfg, "[layout]\nouter_gap = 20\n").unwrap();
    kwm.expect_geometry("red", (20, 20, 616, 680));
    kwm.wait_for(
        |shot| greenish(shot.rgb(640, 30)),
        "the error replaced by 'reloaded'",
    );
}

#[test]
fn a_broken_config_at_start_falls_back_to_the_defaults() {
    let kwm = Kwm::start("broken-start", "[layout]\ngap = [1, 2]\n");
    kwm.wait_for(|shot| reddish(shot.rgb(640, 30)), "a red error banner");
    kwm.spawn_client("red", "ff0000");
    kwm.expect_geometry("red", (8, 8, 628, 704));
}

fn outputs(kwm: &Kwm) -> Vec<(String, i32, i32, i32, i32, f64, bool)> {
    let Reply::Outputs { outputs } = kwm.send(Request::Outputs) else {
        panic!("no output list");
    };
    outputs
        .into_iter()
        .map(|o| (o.name, o.x, o.y, o.width, o.height, o.scale, o.focused))
        .collect()
}

#[test]
fn screens_share_workspaces_and_each_has_its_own_layout() {
    let config = "[animations]\nenabled = false\n[outputs.\"HEADLESS-2\"]\nscale = 2.0\n";
    let kwm = Kwm::start_full("screens", config, &[], "1280x720,1600x1200");
    let one = |focused| ("HEADLESS-1".to_string(), 0, 0, 1280, 720, 1.0, focused);
    let two = |x, focused| ("HEADLESS-2".to_string(), x, 0, 800, 600, 2.0, focused);
    assert_eq!(outputs(&kwm), vec![one(true), two(1280, false)]);

    kwm.spawn_client("red", "ff0000");
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.action("focus-output-right");
    assert_eq!(outputs(&kwm), vec![one(false), two(1280, true)]);
    kwm.spawn_client("green", "00ff00");
    kwm.expect_geometry("green", (1288, 8, 388, 584));
    let on = |output: &str, x, y, color| {
        wait_for(Duration::from_secs(5), || {
            close(kwm.screenshot_of(Some(output)).rgb(x, y), color).then_some(())
        })
        .unwrap_or_else(|| {
            let got = kwm.screenshot_of(Some(output)).rgb(x, y);
            panic!("{output} at {x},{y}: want {color:?}, got {got:?}")
        })
    };
    on("HEADLESS-2", 400, 600, GREEN);
    on("HEADLESS-1", 320, 360, RED);

    // One workspace switch changes every screen.
    kwm.action("focus-workspace 2");
    assert!(!kwm.window("red").visible && !kwm.window("green").visible);
    on("HEADLESS-2", 400, 600, CLEAR);
    kwm.action("focus-workspace 1");
    assert!(kwm.window("green").focused);

    kwm.action("set-layout master");
    let Reply::Workspaces { workspaces } = kwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    assert_eq!(workspaces[0].layout, "master");
    assert_eq!(workspaces[0].windows.len(), 2);
    kwm.action("focus-output-left");
    let Reply::Workspaces { workspaces } = kwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    assert_eq!(workspaces[0].layout, "scrolling");

    // The window follows when sent to the other screen.
    kwm.action("focus-output-right");
    kwm.action("move-to-output-left");
    kwm.expect_geometry("green", (644, 8, 628, 704));
    assert!(kwm.window("green").focused);
    assert_eq!(outputs(&kwm), vec![one(true), two(1280, false)]);

    // Screens move when the config says so.
    let path = kwm.dir.join("cfg/kwm/config.toml");
    std::fs::write(&path, format!("{config}position = {{ x = -800, y = 0 }}\n")).unwrap();
    wait_for(Duration::from_secs(5), || {
        (outputs(&kwm) == vec![one(true), two(-800, false)]).then_some(())
    })
    .unwrap_or_else(|| panic!("screens did not move: {:?}", outputs(&kwm)));
    kwm.expect_geometry("red", (8, 8, 628, 704));
}

/// A swipe of `steps` moves 20 ms apart, held still for `pause_ms` before the fingers lift.
fn swipe(kwm: &Kwm, fingers: u32, steps: u32, dx: f64) {
    swipe_paused(kwm, fingers, steps, dx, 0);
}

fn swipe_paused(kwm: &Kwm, fingers: u32, steps: u32, dx: f64, pause_ms: u64) {
    use kwm_ipc::SwipePhase::*;
    let send = |phase, dx, time_us| {
        assert_eq!(
            kwm.send(Request::Swipe {
                phase,
                fingers,
                dx,
                dy: 0.0,
                time_us,
            }),
            Reply::Ok
        );
    };
    send(Begin, 0.0, 0);
    for i in 1..=steps {
        send(Update, dx, i as u64 * 20_000);
    }
    send(End, 0.0, steps as u64 * 20_000 + pause_ms * 1000);
}

fn active_workspace(kwm: &Kwm) -> usize {
    let Reply::Workspaces { workspaces } = kwm.send(Request::Workspaces) else {
        panic!("no workspace list");
    };
    workspaces.iter().find(|w| w.active).unwrap().number
}

#[test]
fn touchpad_swipes_scroll_the_view_and_switch_workspaces() {
    let kwm = Kwm::start("swipes", "[animations]\nenabled = false\n");
    for (app, color) in [("red", "ff0000"), ("green", "00ff00"), ("blue", "0000ff")] {
        kwm.spawn_client(app, color);
        kwm.wait_for_window(app);
    }
    kwm.action("focus-first");
    kwm.expect_geometry("red", (8, 8, 628, 704));

    // Three fingers to the left: the view follows and settles on the nearest snapping point,
    // here the next column centred, which gets the focus.
    swipe(&kwm, 3, 15, -10.0);
    kwm.expect_geometry("green", (326, 8, 628, 704));
    assert!(kwm.window("green").focused);

    // Four fingers far enough to the left: the next workspace.
    swipe(&kwm, 4, 25, -10.0);
    assert_eq!(active_workspace(&kwm), 2);
    assert!(!kwm.window("green").visible);
    // A short swipe back, held still before letting go, is not enough and stays.
    swipe_paused(&kwm, 4, 5, 10.0, 300);
    assert_eq!(active_workspace(&kwm), 2);
    swipe(&kwm, 4, 25, 10.0);
    assert_eq!(active_workspace(&kwm), 1);
    // Two fingers are left to the programs (scrolling).
    swipe(&kwm, 2, 25, -10.0);
    assert_eq!(active_workspace(&kwm), 1);
}

#[test]
fn a_held_workspace_swipe_shows_both_workspaces() {
    use kwm_ipc::SwipePhase::*;
    let kwm = Kwm::start("held-swipe", "");
    kwm.spawn_client("red", "ff0000");
    kwm.expect_geometry("red", (8, 8, 628, 704));
    kwm.action("focus-workspace 2");
    kwm.spawn_client("green", "00ff00");
    kwm.expect_geometry("green", (8, 8, 628, 704));
    kwm.action("focus-workspace 1");
    kwm.wait_for_pixels(&[((320, 360), RED)]);

    let send = |phase, dx: f64, t: u64| {
        kwm.send(Request::Swipe {
            phase,
            fingers: 4,
            dx,
            dy: 0.0,
            time_us: t * 20_000,
        })
    };
    send(Begin, 0.0, 0);
    for t in 1..=15 {
        send(Update, -10.0, t);
    }
    // Half way: the first workspace has slid half out to the left, the second half in.
    kwm.wait_for_pixels(&[((320, 360), CLEAR), ((900, 360), GREEN)]);
    send(End, 0.0, 16);
    kwm.wait_for_pixels(&[((320, 360), GREEN)]);
    assert_eq!(active_workspace(&kwm), 2);
}
