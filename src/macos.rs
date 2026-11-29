//! Receives files opened by Finder through the Cocoa application delegate.

use std::path::PathBuf;
use std::sync::{Mutex, Once, OnceLock};

use iced::futures::channel::mpsc;
use iced::futures::{Stream, StreamExt};
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{ffi, msg_send, sel};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSArray, NSString};

static SENDER: OnceLock<mpsc::UnboundedSender<PathBuf>> = OnceLock::new();
static RECEIVER: Mutex<Option<mpsc::UnboundedReceiver<PathBuf>>> = Mutex::new(None);

type OpenFiles =
    unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut NSApplication, *mut NSArray<NSString>);

unsafe extern "C-unwind" fn open_files(
    _this: *mut AnyObject,
    _command: Sel,
    _application: *mut NSApplication,
    files: *mut NSArray<NSString>,
) {
    crate::trace::mark("macos open files");
    if files.is_null() {
        return;
    }

    let files = unsafe { &*files };
    for index in 0..files.count() {
        let path = PathBuf::from(files.objectAtIndex(index).to_string());
        crate::trace::note(|| format!("macos open path: {}", path.display()));
        if let Some(sender) = SENDER.get() {
            let _ = sender.unbounded_send(path);
        }
    }
}

/// Adds `application:openFiles:` to winit's existing application delegate.
pub fn install() {
    static INSTALL: Once = Once::new();

    INSTALL.call_once(|| {
        let (sender, receiver) = mpsc::unbounded();
        let _ = SENDER.set(sender);
        *RECEIVER.lock().unwrap() = Some(receiver);

        let main_thread = objc2_foundation::MainThreadMarker::new().unwrap();
        let application = NSApplication::sharedApplication(main_thread);
        let delegate: *mut AnyObject = unsafe { msg_send![&*application, delegate] };
        assert!(!delegate.is_null(), "winit application delegate is missing");
        let class = unsafe { ffi::object_getClass(delegate) } as *mut AnyClass;

        // SAFETY: `application:openFiles:` returns void and takes two object
        // arguments, matching `OpenFiles`; the selector encoding is `v@:@@`.
        let implementation: Imp = unsafe { std::mem::transmute(open_files as OpenFiles) };
        let added = unsafe {
            ffi::class_addMethod(
                class,
                sel!(application:openFiles:),
                implementation,
                c"v@:@@".as_ptr(),
            )
        };
        assert!(added.as_bool(), "failed to install application:openFiles:");
        crate::trace::mark("macos delegate installed");
    });
}

/// Streams both startup events and files opened while the app is running.
pub fn open_documents() -> impl Stream<Item = PathBuf> {
    let receiver = RECEIVER.lock().unwrap().take();

    iced::futures::stream::unfold(receiver, |receiver| async move {
        let mut receiver = receiver?;
        let path = receiver.next().await?;
        Some((path, Some(receiver)))
    })
}
