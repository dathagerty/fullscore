//! What iPads and iPhones need beyond what winit and eframe do.

pub mod files;

use eframe::NativeOptions;
use eframe::egui::epaint::MarginF32;
use eframe::egui::{Context, RawInput, SafeAreaInsets};
use eframe::egui_wgpu::WgpuSetup;
use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{ClassType, MainThreadMarker, Message, define_class, msg_send};
use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryOptions, AVAudioSessionCategoryPlayback};
use objc2_foundation::NSSet;
use objc2_ui_kit::{
    UICoordinateSpace, UIOpenURLContext, UIResponder, UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIView, UIWindow, UIWindowScene,
    UIWindowSceneDelegate,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::time::{Duration, Instant};

thread_local! {
    /// What winit draws into, and the scene that should show it: whichever comes first waits here.
    static VIEW: RefCell<Option<Retained<UIView>>> = const { RefCell::new(None) };
    static SCENE: RefCell<Option<Retained<UIWindowScene>>> = const { RefCell::new(None) };
    /// Until when the screen may still be turning.
    static TURNING: Cell<Option<Instant>> = const { Cell::new(None) };
    /// How far the screen's edges are taken up, and when that was found out.
    static EDGES: Cell<Option<(Instant, MarginF32)>> = const { Cell::new(None) };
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
        fn connect(&self, scene: &UIScene, _: &UISceneSession, options: &UISceneConnectionOptions) {
            // Its header says that there always is a set, but without files there is none.
            // SAFETY: the type is the one UIKit documents, but for that.
            let given: Option<Retained<NSSet<UIOpenURLContext>>> = unsafe { msg_send![options, URLContexts] };
            if let Some(files) = given {
                files::given(&files);
            }
            if let Ok(scene) = scene.retain().downcast::<UIWindowScene>() {
                SCENE.set(Some(scene));
                join();
            }
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn open(&self, _: &UIScene, files: &NSSet<UIOpenURLContext>) {
            files::given(files);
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

/// Says how far the screen's edges are taken up. egui asks for that too, but asks winit's window,
/// which keeps the edges it began with when a phone turns. Only a new window knows them.
pub fn keep_clear(ctx: &Context, input: &mut RawInput) {
    if input.screen_rect.is_some_and(|r| r != ctx.viewport_rect()) {
        TURNING.set(Some(Instant::now() + Duration::from_secs(1)));
    }
    let known = EDGES.get().filter(|(when, _)| !turning() && when.elapsed() < Duration::from_secs(1));
    let edges = known.map(|(_, e)| e).or_else(|| {
        let scene = window()?.windowScene()?;
        let i = UIWindow::initWithWindowScene(main_thread().alloc(), &scene).safeAreaInsets();
        let e = MarginF32 { left: i.left as f32, right: i.right as f32, top: i.top as f32, bottom: i.bottom as f32 };
        EDGES.set(Some((Instant::now(), e)));
        Some(e)
    });
    if let Some(e) = edges {
        input.safe_area_insets = Some(SafeAreaInsets(e));
    }
}

fn turning() -> bool {
    TURNING.get().is_some_and(|end| Instant::now() < end)
}

/// Goes on drawing while the screen turns, as nothing tells when its edges have changed. To be
/// called while drawing: egui forgets what is asked for before.
pub fn settle(ctx: &Context) {
    if turning() {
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
