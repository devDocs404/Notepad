//! What macOS tells an app through its delegate, not through the window.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSApplicationTerminateReply};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSURL};
use std::path::PathBuf;

pub enum AppEvent {
    /// Files from Finder, the Dock or Open With.
    Open(Vec<PathBuf>),
    /// Quit was chosen. The app ends itself once it has saved or asked.
    Quit,
}

type Handler = Box<dyn Fn(AppEvent)>;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Handler]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _: &NSApplication, urls: &NSArray<NSURL>) {
            let files: Vec<PathBuf> = urls.iter().filter_map(|u| u.path()).map(|p| p.to_string().into()).collect();
            self.ivars()(AppEvent::Open(files));
        }

        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _: &NSApplication) -> NSApplicationTerminateReply {
            self.ivars()(AppEvent::Quit);
            NSApplicationTerminateReply::TerminateCancel
        }
    }
);

/// Calls `f` for these events. Call it on the main thread, after the event loop is made.
pub fn on_app_event(f: impl Fn(AppEvent) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let this = Delegate::alloc(mtm).set_ivars(Box::new(f) as Handler);
    let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
    NSApplication::sharedApplication(mtm).setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The app holds it weakly, and needs it until the end.
    std::mem::forget(delegate);
}
