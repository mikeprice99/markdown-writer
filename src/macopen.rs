//! Opening documents from Finder on a Mac: double-clicking a Markdown file,
//! "Open With", or dropping one on the app's Dock icon.
//!
//! macOS hands those files to the application delegate's
//! `application:openURLs:` method. The window library's delegate doesn't have
//! one, so this adds it, just before launching finishes (in time for the
//! files that started the app). The files wait here until the app takes them.

use block2::RcBlock;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, msg_send, sel};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSString, NSURL};
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock};

static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static WAKE: OnceLock<eframe::egui::Context> = OnceLock::new();

/// Get ready to receive files. Call before the app starts running.
pub fn listen() {
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
    let block = RcBlock::new(|_: NonNull<NSNotification>| unsafe { add_open_method() });
    // The observer stays for the life of the app.
    let observer = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block) };
    std::mem::forget(observer);
}

/// Wake the app when files arrive while it's running.
pub fn set_waker(ctx: &eframe::egui::Context) {
    let _ = WAKE.set(ctx.clone());
}

/// The files macOS asked to open since last time.
pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *OPENED.lock().unwrap_or_else(|e| e.into_inner()))
}

unsafe fn add_open_method() {
    let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
    if app.is_null() {
        return;
    }
    let delegate: *mut AnyObject = msg_send![app, delegate];
    if delegate.is_null() {
        return;
    }
    let cls = (*delegate).class() as *const AnyClass as *mut AnyClass;
    let f: unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *const NSArray<NSURL>) = open_urls;
    let imp: Imp = std::mem::transmute(f);
    // Leaves an existing method alone, should the window library ever add one.
    objc2::ffi::class_addMethod(cls, sel!(application:openURLs:), imp, c"v@:@@".as_ptr());
}

unsafe extern "C-unwind" fn open_urls(_this: *mut AnyObject, _cmd: Sel, _app: *mut AnyObject, urls: *const NSArray<NSURL>) {
    let Some(urls) = urls.as_ref() else { return };
    let paths: Vec<PathBuf> = urls.iter().filter_map(|u| u.to_file_path()).collect();
    OPENED.lock().unwrap_or_else(|e| e.into_inner()).extend(paths);
    if let Some(ctx) = WAKE.get() {
        ctx.request_repaint();
    }
}
