// SPDX-License-Identifier: GPL-3.0-only
//! What macOS asks of the app itself (ADR 0067 D9): whether it may quit, when the Dock's Quit is chosen, the person
//! logs out, the Mac restarts or shuts down, or another program asks; and to come forward, when its Dock icon is
//! clicked or it is opened again from Finder or Spotlight while it runs. AppKit asks the application's delegate,
//! which belongs to the window library (winit). It answers neither question, so both answers are added to its
//! class here. winit never replaces its delegate, and panics once the application has another, so the class is the
//! only place they can go.

use objc2::encode::Encode;
use objc2::ffi::{NSUInteger, class_addMethod};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, class, msg_send, sel};
use std::cell::RefCell;
use std::ffi::CString;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// What to do when macOS asks.
struct Asked {
    may_quit: Box<dyn Fn() -> bool>,
    reopen: Box<dyn Fn()>,
}

thread_local! {
    /// Set once on the main thread, which is where AppKit asks.
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

/// `NSTerminateCancel` and `NSTerminateNow`, AppKit's answers to `applicationShouldTerminate:`.
const CANCEL: NSUInteger = 0;
const NOW: NSUInteger = 1;

type ShouldTerminate = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> NSUInteger;
type ShouldReopen = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool;

/// Answer macOS's requests to quit and to come forward. `may_quit` says whether the program may end at once: when
/// it says no, nothing ends, and it is up to the program to ask the person (logging out, restarting or shutting
/// down stops, and macOS says that Shellglow stopped it). When it says yes, AppKit ends the process as soon as
/// `may_quit` returns, without going back to the event loop, so whatever has to happen before the end happens in
/// `may_quit`. `reopen` is called when the Dock icon is clicked or the app is opened again, whatever is on screen,
/// and AppKit does nothing more. Both run on the main thread while AppKit waits, and stay until the program ends.
///
/// # Errors
/// When this isn't the main thread, the application has no delegate (the window library hasn't made its event loop
/// yet), or the delegate already answers one of the two questions itself.
pub fn on_app_requests(may_quit: impl Fn() -> bool + 'static, reopen: impl Fn() + 'static) -> io::Result<()> {
    if MainThreadMarker::new().is_none() {
        return Err(io::Error::other("macOS asks the main thread only"));
    }
    // SAFETY: `+[NSApplication sharedApplication]` takes no arguments and returns the one application object,
    // made if there was none, on the main thread (checked above). The window library made it already.
    let app: *mut AnyObject = unsafe { msg_send![class!(NSApplication), sharedApplication] };
    // SAFETY: `-[NSApplication delegate]` takes no arguments and returns the delegate or nil, as a raw pointer
    // that isn't kept past this function. `app` is the application object, never nil.
    let delegate: *mut AnyObject = unsafe { msg_send![app, delegate] };
    // SAFETY: a delegate that isn't nil is a live object: the window library keeps it for as long as the program
    // runs, and it is only read here, on the main thread.
    let Some(delegate) = (unsafe { delegate.as_ref() }) else {
        return Err(io::Error::other("the application has no delegate yet"));
    };
    let class = delegate.class();
    let terminate = sel!(applicationShouldTerminate:);
    let reopen_sel = sel!(applicationShouldHandleReopen:hasVisibleWindows:);
    // Both or neither: one answered already, by the class or one it comes from, is said before anything is added.
    if let Some(name) = [terminate, reopen_sel].into_iter().find(|&s| class.instance_method(s).is_some()) {
        return Err(io::Error::other(format!("the delegate answers {name} itself")));
    }
    ASKED.with(|a| {
        *a.borrow_mut() = Some(Asked { may_quit: Box::new(may_quit), reopen: Box::new(reopen) });
    });
    let id = <*mut AnyObject>::ENCODING;
    let sel = Sel::ENCODING;
    // SAFETY: an `Imp` is called with the arguments its type encoding says, and the encoding given with it is
    // this function's: it returns an `NSUInteger` and takes the receiver, the selector and the application. The
    // two function pointer types have the same size and calling convention.
    let imp = unsafe { std::mem::transmute::<ShouldTerminate, Imp>(should_terminate) };
    add(class, terminate, imp, &format!("{}{id}{sel}{id}", NSUInteger::ENCODING))?;
    // SAFETY: as above: the encoding says it returns a `BOOL` and takes the receiver, the selector, the
    // application and a `BOOL`.
    let imp = unsafe { std::mem::transmute::<ShouldReopen, Imp>(should_reopen) };
    let bool = Bool::ENCODING;
    add(class, reopen_sel, imp, &format!("{bool}{id}{sel}{id}{bool}"))?;
    // AppKit may note what a delegate answers when it is given one. Given the same one again, it sees the two
    // answers added above.
    let delegate = std::ptr::from_ref(delegate).cast_mut();
    // SAFETY: `-[NSApplication setDelegate:]` takes an object or nil and returns nothing. The application holds its
    // delegate weakly, and the window library keeps a strong reference of its own, so the delegate lives on while
    // the application has none for a moment. Both calls are on the main thread (checked above).
    unsafe {
        let () = msg_send![app, setDelegate: std::ptr::null_mut::<AnyObject>()];
        let () = msg_send![app, setDelegate: delegate];
    }
    Ok(())
}

/// Give `class` the method `name`, which it doesn't have (checked by the caller).
fn add(class: &AnyClass, name: Sel, imp: Imp, types: &str) -> io::Result<()> {
    let types = CString::new(types).map_err(io::Error::other)?;
    // SAFETY: the class is a live, registered class, and a method may be added to it at any time. The runtime
    // copies `types`, a NUL-terminated encoding that matches `imp` (see the caller). A method the class has
    // already is never replaced: the runtime refuses, and that is said.
    let added = unsafe { class_addMethod(std::ptr::from_ref(class).cast_mut(), name, imp, types.as_ptr()) };
    if added.as_bool() {
        Ok(())
    } else {
        Err(io::Error::other(format!("the delegate answers {name} itself")))
    }
}

/// `-applicationShouldTerminate:`. A panic is never let into AppKit: then nothing ends.
extern "C-unwind" fn should_terminate(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> NSUInteger {
    let may =
        catch_unwind(AssertUnwindSafe(|| ASKED.with(|a| a.borrow().as_ref().is_none_or(|a| (a.may_quit)()))));
    if may.unwrap_or(false) { NOW } else { CANCEL }
}

/// `-applicationShouldHandleReopen:hasVisibleWindows:`. Asked whatever is on screen: another window of the program
/// (help, a tab of its own) may be, while the one to bring back isn't. AppKit is told it was handled.
extern "C-unwind" fn should_reopen(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: Bool) -> Bool {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        ASKED.with(|a| {
            if let Some(a) = a.borrow().as_ref() {
                (a.reopen)();
            }
        });
    }));
    Bool::NO
}
