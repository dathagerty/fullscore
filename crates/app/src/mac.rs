//! What the Mac needs beyond what winit and eframe do: files that the Finder asks us to open.

use crate::given::give;
use block2::RcBlock;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{ffi, sel};
use objc2_foundation::{NSArray, NSNotificationCenter, NSURL, ns_string};
use std::path::PathBuf;

/// To be called before the app starts. The Finder names no files on the command line: it asks the
/// application's delegate, which is winit's, and winit 0.30 doesn't know the question. So the
/// delegate is taught it, once it exists and before the first is asked.
pub fn begin() {
    let teach = RcBlock::new(|_| {
        let Some(class) = AnyClass::get(c"WinitApplicationDelegate") else {
            return log::warn!("Files can't be opened from the Finder");
        };
        // SAFETY: the function is what the types say: it returns nothing and takes the two things
        // every method does, the application and an array. Classes live forever.
        let added = unsafe {
            let open = std::mem::transmute::<Open, Imp>(open);
            ffi::class_addMethod(std::ptr::from_ref(class).cast_mut(), sel!(application:openURLs:), open, c"v@:@@".as_ptr())
        };
        if !added.as_bool() {
            log::warn!("Files from the Finder go to someone else");
        }
    });
    // SAFETY: with no queue the block is called where the notification is posted, on this thread.
    unsafe {
        let name = ns_string!("NSApplicationWillFinishLaunchingNotification");
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(Some(name), None, None, &teach);
    }
}

type Open = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, &NSArray<NSURL>);

extern "C-unwind" fn open(_: *mut AnyObject, _: Sel, _: *mut AnyObject, urls: &NSArray<NSURL>) {
    for path in urls.iter().filter_map(|u| u.path()) {
        give(&PathBuf::from(path.to_string()));
    }
}
