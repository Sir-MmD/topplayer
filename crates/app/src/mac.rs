//! Files that are double-clicked in the Finder or dropped on the Dock icon. macOS hands them to
//! the running program instead of starting it again.

use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSArray, NSURL};

unsafe extern "C-unwind" fn open(_: *mut AnyObject, _: Sel, _: *mut AnyObject, urls: *mut NSArray<NSURL>) {
    let Some(urls) = (unsafe { urls.as_ref() }) else { return };
    let files: Vec<String> = urls.iter().filter_map(|u| u.absoluteString()).map(|a| crate::address::path_of(&a.to_string())).collect();
    crate::later(move |a| {
        a.open(files);
        a.raise();
    });
}

/// Call this after the window exists and before the program runs.
pub fn listen() {
    let Some(here) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(here);
    // The window library needs its own delegate, so ours can only be a further method of that one.
    let Some(delegate) = app.delegate() else { return };
    let class = AsRef::<AnyObject>::as_ref(&*delegate).class();
    unsafe {
        let method = std::mem::transmute::<unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut NSArray<NSURL>), Imp>(open);
        objc2::ffi::class_addMethod(std::ptr::from_ref(class).cast_mut(), sel!(application:openURLs:), method, c"v@:@@".as_ptr());
    }
    // Makes AppKit look again at what the delegate can do.
    app.setDelegate(Some(&delegate));
}
