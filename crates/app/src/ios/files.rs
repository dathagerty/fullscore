//! Opening and saving through the Files app.

use super::{main_thread, window};
use crate::files::Reply;
use eframe::egui::Context;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSArray, NSSet, NSString, NSURL};
use objc2_ui_kit::{UIDocumentPickerDelegate, UIDocumentPickerViewController, UIOpenURLContext};
use objc2_uniform_type_identifiers::{UTType, UTTypeItem};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

thread_local! {
    /// The picker holds its delegate only weakly. The last one stays until the next replaces it.
    static ASKING: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
}

struct Asking {
    tx: Sender<Reply>,
    ctx: Context,
    /// The file being saved, until it has been copied to where it should go.
    saving: Option<PathBuf>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Asking]
    struct Delegate;

    // SAFETY: NSObjectProtocol asks nothing more.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the signatures are those UIKit documents.
    unsafe impl UIDocumentPickerDelegate for Delegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let path = urls.firstObject().and_then(|u| u.path()).map(|p| PathBuf::from(p.to_string()));
            self.done(path);
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _: &UIDocumentPickerViewController) {
            self.done(None);
        }
    }
);

impl Delegate {
    fn done(&self, path: Option<PathBuf>) {
        let Asking { tx, ctx, saving } = self.ivars();
        if let Some(ours) = saving {
            let _ = std::fs::remove_file(ours);
        }
        if let Some(path) = path {
            let name = name(&path);
            let _ = tx.send(match saving {
                Some(_) => Reply::Notice(format!("Saved {name}.")),
                None => {
                    let read = std::fs::read(&path);
                    // It was a copy made for us.
                    let _ = std::fs::remove_file(&path);
                    match read {
                        Ok(bytes) => Reply::Opened { name, bytes },
                        Err(e) => Reply::Notice(format!("Couldn't open {name}: {e}.")),
                    }
                }
            });
        }
        ctx.request_repaint();
    }
}

fn name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Takes the files that other apps have for us: Files, Mail, or whichever shares one.
pub fn given(files: &NSSet<UIOpenURLContext>) {
    for file in files {
        let url = file.URL();
        let Some(path) = url.path().map(|p| PathBuf::from(p.to_string())) else { continue };
        // Those that stay where they are may only be read in between.
        let lent = unsafe { url.startAccessingSecurityScopedResource() };
        crate::given::give(&path);
        if lent {
            unsafe { url.stopAccessingSecurityScopedResource() };
        }
        if !file.options().openInPlace() && crate::shelf::id_of(&path).is_none() {
            // It was a copy made for us, and no score of ours.
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// Files lists kinds by their names, and other apps may have named ours, so any may be picked.
pub fn open(tx: Sender<Reply>, ctx: Context) {
    let types = NSArray::from_slice(&[unsafe { UTTypeItem }]);
    let picker = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
        UIDocumentPickerViewController::alloc(main_thread()),
        &types as &NSArray<UTType>,
        true,
    );
    ask(&picker, Asking { tx, ctx, saving: None });
}

pub fn save(tx: Sender<Reply>, ctx: Context, name: String, bytes: Vec<u8>) {
    let path = std::env::temp_dir().join(name);
    if let Err(e) = std::fs::write(&path, bytes) {
        let _ = tx.send(Reply::Notice(format!("Couldn't save: {e}.")));
        return;
    }
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let picker = UIDocumentPickerViewController::initForExportingURLs_asCopy(
        UIDocumentPickerViewController::alloc(main_thread()),
        &NSArray::from_retained_slice(&[url]),
        true,
    );
    ask(&picker, Asking { tx, ctx, saving: Some(path) });
}

fn ask(picker: &UIDocumentPickerViewController, asking: Asking) {
    let Some(root) = window().and_then(|w| w.rootViewController()) else { return };
    let delegate = Delegate::alloc(main_thread()).set_ivars(asking);
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    ASKING.set(Some(delegate));
    root.presentViewController_animated_completion(picker, true, None);
}
