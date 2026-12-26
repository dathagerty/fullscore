//! What iPads and iPhones need beyond what winit and eframe do.

pub mod files;

use eframe::NativeOptions;
use eframe::egui::epaint::MarginF32;
use eframe::egui::{Context, RawInput, SafeAreaInsets};
use eframe::egui_wgpu::WgpuSetup;
use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{ClassType, MainThreadMarker, Message, define_class};
use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayback};
use objc2_ui_kit::{
    UICoordinateSpace, UIResponder, UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIView, UIWindow, UIWindowScene,
    UIWindowSceneDelegate,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

thread_local! {
    /// What winit draws into, and the scene that should show it: whichever comes first waits here.
    static VIEW: RefCell<Option<Retained<UIView>>> = const { RefCell::new(None) };
    static SCENE: RefCell<Option<Retained<UIWindowScene>>> = const { RefCell::new(None) };
    /// Until when the screen may still be turning.
    static TURNING: Cell<Option<Instant>> = const { Cell::new(None) };
}

define_class!(
    // SAFETY: UIResponder asks nothing of its subclasses, and this has no Drop.
    #[unsafe(super(UIResponder))]
    #[thread_kind = objc2::MainThreadOnly]
    // Info.plist names it.
    #[name = "FullscoreScene"]
    struct SceneDelegate;

    // SAFETY: NSObjectProtocol asks nothing more.
    unsafe impl NSObjectProtocol for SceneDelegate {}

    // SAFETY: the signature is the one UIKit documents.
    unsafe impl UISceneDelegate for SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn connect(&self, scene: &UIScene, _: &UISceneSession, _: &UISceneConnectionOptions) {
            if let Ok(scene) = scene.retain().downcast::<UIWindowScene>() {
                SCENE.set(Some(scene));
                join();
            }
        }
    }

    // SAFETY: as above.
    unsafe impl UIWindowSceneDelegate for SceneDelegate {}
);

/// Before anything else: UIKit looks the class up by name.
pub fn begin() {
    SceneDelegate::class();
}

/// Apps built with the iOS 27 SDK must live in a scene, which winit 0.30 knows nothing about: it
/// makes a window that belongs to none, and stays black. Call once the window exists.
pub fn show(window: &impl HasWindowHandle) {
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::UiKit(h) = handle.as_raw() else { return };
    // SAFETY: winit's handle points to its view, which is alive as long as the handle.
    VIEW.set(unsafe { Retained::retain(h.ui_view.cast::<UIView>().as_ptr()) });
    join();
}

fn join() {
    let (Some(window), Some(scene)) = (window(), SCENE.with_borrow(Clone::clone)) else { return };
    if window.windowScene().is_some_and(|s| s == scene) {
        return;
    }
    window.setWindowScene(Some(&scene));
    #[expect(deprecated, reason = "what replaces it is not on older systems")]
    window.setFrame(scene.coordinateSpace().bounds());
    window.makeKeyAndVisible();
}

fn window() -> Option<Retained<UIWindow>> {
    VIEW.with_borrow(|v| v.as_ref()?.window())
}

pub fn set(options: &mut NativeOptions) {
    // Where the open score is kept between runs.
    options.persistence_path = std::env::home_dir().map(|h| h.join("Library/Application Support/Fullscore/app.ron"));
    // The system decides on that.
    options.persist_window = false;
    options.viewport.inner_size = None;
    // eframe asks for slightly more than an A10 or the simulator has, and nothing here needs it.
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        let usual = setup.device_descriptor.clone();
        setup.device_descriptor = Arc::new(move |adapter| {
            let mut wanted = usual(adapter);
            wanted.required_limits = wanted.required_limits.or_worse_values_from(&adapter.limits());
            wanted
        });
    }
}

/// Says how far the screen's edges are taken up. egui asks for that too, but as soon as the screen
/// turns, when UIKit doesn't know yet.
pub fn keep_clear(ctx: &Context, input: &mut RawInput) {
    let Some(window) = window() else { return };
    let i = window.safeAreaInsets();
    let now = SafeAreaInsets(MarginF32 { left: i.left as f32, right: i.right as f32, top: i.top as f32, bottom: i.bottom as f32 });
    if input.screen_rect.is_some_and(|r| r != ctx.viewport_rect()) {
        TURNING.set(Some(Instant::now() + Duration::from_secs(1)));
    }
    input.safe_area_insets = Some(now);
    let v = VIEW.with_borrow(|v| v.as_ref().map(|v| (v.frame(), v.safeAreaInsets())));
    let menu = eframe::egui::Popup::is_any_open(ctx);
    trace(format!("rect {:?} window {:?} edges {now:?} view {v:?} menu {menu}", input.screen_rect, window.frame()));
    for e in &input.events {
        trace(format!("event {e:?}"));
    }
}

/// For tests on simulated devices: notes down what iOS says and what comes of it.
fn trace(what: String) {
    thread_local!(static LAST: RefCell<(String, Option<Instant>)> = const { RefCell::new((String::new(), None)) });
    let Some(path) = std::env::var_os("FULLSCORE_TRACE").and(std::env::home_dir()).map(|h| h.join("Library/trace.txt")) else { return };
    LAST.with_borrow_mut(|(last, begun)| {
        if *last != what {
            let t = begun.get_or_insert_with(Instant::now).elapsed().as_millis();
            if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
                let _ = writeln!(f, "{t:6} {what}");
            }
            *last = what;
        }
    });
}

/// Goes on drawing while the screen turns, as nothing tells when its edges have changed. To be
/// called while drawing: egui forgets what is asked for before.
pub fn settle(ctx: &Context) {
    if TURNING.get().is_some_and(|end| Instant::now() < end) {
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}

/// Plays even when the device is set to silent, as music apps do, and along with other apps, so
/// that a recording can be written down while it plays.
pub fn be_heard() {
    let result = unsafe {
        let session = AVAudioSession::sharedInstance();
        AVAudioSessionCategoryPlayback.map_or(Ok(()), |c| session.setCategory_withOptions_error(c, AVAudioSessionCategoryOptions::MixWithOthers)).and_then(|()| session.setActive_error(true))
    };
    if let Err(e) = result {
        eprintln!("The sound session: {e}");
    }
}

fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("eframe runs the app on the main thread")
}
