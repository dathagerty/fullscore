//! What iPads and iPhones need beyond what winit and eframe do.

pub mod files;

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{ClassType, MainThreadMarker, Message, define_class};
use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryPlayback};
use objc2_ui_kit::{
    UICoordinateSpace, UIResponder, UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIView, UIWindow, UIWindowScene,
    UIWindowSceneDelegate,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::RefCell;
use std::path::PathBuf;

thread_local! {
    /// What winit draws into, and the scene that should show it: whichever comes first waits here.
    static VIEW: RefCell<Option<Retained<UIView>>> = const { RefCell::new(None) };
    static SCENE: RefCell<Option<Retained<UIWindowScene>>> = const { RefCell::new(None) };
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

/// Where the open score is kept between runs.
pub fn storage() -> Option<PathBuf> {
    std::env::home_dir().map(|h| h.join("Library/Application Support/Fullscore/app.ron"))
}

/// Plays even when the device is set to silent, as music apps do.
pub fn be_heard() {
    let result = unsafe {
        let session = AVAudioSession::sharedInstance();
        AVAudioSessionCategoryPlayback.map_or(Ok(()), |c| session.setCategory_error(c)).and_then(|()| session.setActive_error(true))
    };
    if let Err(e) = result {
        eprintln!("The sound session: {e}");
    }
}

fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("eframe runs the app on the main thread")
}
