//! Direkte Aufrufe von macOS: Fenster zeigen und verstecken, Dateien annehmen, Dinge öffnen.

use std::cell::RefCell;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use block2::RcBlock;
use eframe::egui::Context;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, NSObject, Sel};
use objc2::{AnyThread, MainThreadMarker, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSPasteboard, NSView, NSWindow};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSArray, NSBundle, NSOperationQueue, NSProcessInfo,
    NSString, NSURL,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

thread_local! {
    static CONTENT: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
}

static CONTEXT: OnceLock<Context> = OnceLock::new();
/// Vom Finder übergebene Dateien, auch solche, die vor dem Start des Fensters kommen.
static FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Merkt sich das Fenster der App.
pub fn attach(window: &impl HasWindowHandle, ctx: &Context) {
    let _ = CONTEXT.set(ctx.clone());
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    // SAFETY: winit garantiert einen gültigen NSView, solange das Fenster lebt.
    let view = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) };
    CONTENT.with(|c| *c.borrow_mut() = view);
}

pub fn content_view() -> Option<Retained<NSView>> {
    CONTENT.with(|c| c.borrow().clone())
}

fn window() -> Option<Retained<NSWindow>> {
    content_view()?.window()
}

pub fn repaint() {
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// Führt etwas im Haupt-Thread aus, auch wenn gerade kein Fenster gezeichnet wird.
pub fn on_main(f: impl FnOnce(MainThreadMarker) + Send + 'static) {
    let f = Mutex::new(Some(f));
    let block = RcBlock::new(move || {
        if let (Some(f), Some(mtm)) = (f.lock().unwrap().take(), MainThreadMarker::new()) {
            f(mtm);
        }
    });
    // SAFETY: Der Block enthält nur `Send`-Werte und läuft höchstens einmal.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

/// Holt das Fenster nach vorn, auch wenn es ausgeblendet war.
pub fn show_window() {
    on_main(|mtm| {
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        if let Some(window) = window() {
            if window.isMiniaturized() {
                window.deminiaturize(None);
            }
            window.makeKeyAndOrderFront(None);
        }
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        repaint();
    });
}

/// Die Schnellsuche braucht eine aktive App, sonst landen Tasten im vorigen Programm.
pub fn wake_for_quick_search() {
    on_main(|mtm| {
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
        repaint();
    });
}

/// Blendet das Fenster und das Dock-Symbol aus; die App läuft in der Menüleiste weiter.
pub fn hide_window() {
    on_main(|mtm| {
        if let Some(window) = window() {
            window.orderOut(None);
        }
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    });
}

pub fn quit() {
    on_main(|mtm| NSApplication::sharedApplication(mtm).terminate(None));
}

/// Dateien, die seit dem letzten Aufruf vom Finder kamen.
pub fn take_files() -> Vec<PathBuf> {
    std::mem::take(&mut FILES.lock().unwrap())
}

fn receive(urls: &NSArray<NSURL>) -> bool {
    let files: Vec<PathBuf> = urls
        .iter()
        .filter(|u| u.isFileURL())
        .filter_map(|u| u.path())
        .map(|p| p.to_string().into())
        .collect();
    let some = !files.is_empty();
    FILES.lock().unwrap().extend(files);
    repaint();
    some
}

extern "C-unwind" fn reopen(_: &NSObject, _: Sel, _: *mut AnyObject, _visible: Bool) -> Bool {
    show_window();
    Bool::YES
}

extern "C-unwind" fn open_urls(_: &NSObject, _: Sel, _: *mut AnyObject, urls: &NSArray<NSURL>) {
    receive(urls);
}

/// Ergänzt die App-Klasse von winit um Klick aufs Dock-Symbol und „Öffnen mit“.
/// Muss vor dem Start der Ereignisschleife laufen.
pub fn extend_delegate() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(delegate) = NSApplication::sharedApplication(mtm).delegate() else { return };
    let object: &AnyObject = (*delegate).as_ref();
    let class: *const AnyClass = object.class();
    // SAFETY: Die Funktionen passen zu den Signaturen in NSApplicationDelegate (arm64: B = bool, Intel: c).
    unsafe {
        macro_rules! imp {
            ($f:expr) => {
                std::mem::transmute::<*const (), Imp>($f as *const ())
            };
        }
        let add = |name: Sel, f: Imp, types: &std::ffi::CStr| {
            objc2::ffi::class_addMethod(class.cast_mut(), name, f, types.as_ptr());
        };
        let f: extern "C-unwind" fn(&NSObject, Sel, *mut AnyObject, Bool) -> Bool = reopen;
        let types = if cfg!(target_arch = "aarch64") { c"B@:@B" } else { c"c@:@c" };
        add(sel!(applicationShouldHandleReopen:hasVisibleWindows:), imp!(f), types);
        let f: extern "C-unwind" fn(&NSObject, Sel, *mut AnyObject, &NSArray<NSURL>) = open_urls;
        add(sel!(application:openURLs:), imp!(f), c"v@:@@");
    }
    // AppKit merkt sich beim Setzen, welche Methoden es gibt.
    NSApplication::sharedApplication(mtm).setDelegate(None);
    NSApplication::sharedApplication(mtm).setDelegate(Some(&delegate));
}

define_class!(
    /// Empfängt „An Papierfenster senden“ aus dem Dienste-Menü.
    // SAFETY: NSObject stellt keine Bedingungen an Unterklassen.
    #[unsafe(super(NSObject))]
    #[name = "PapierfensterDienste"]
    struct Services;

    impl Services {
        #[unsafe(method(sendToPapierfenster:userData:error:))]
        fn send(&self, board: &NSPasteboard, _data: Option<&NSString>, _error: *mut *mut NSString) {
            let classes = NSArray::from_slice(&[objc2::class!(NSURL)]);
            // SAFETY: Es werden nur NSURL angefordert.
            let found = unsafe { board.readObjectsForClasses_options(&classes, None) };
            let urls: Vec<Retained<NSURL>> =
                found.iter().flat_map(|a| a.iter()).filter_map(|o| o.downcast::<NSURL>().ok()).collect();
            receive(&NSArray::from_retained_slice(&urls));
        }
    }
);

/// Meldet das Dienste-Menü an. Der Eintrag selbst steht in der Info.plist.
pub fn offer_services() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: gewöhnliches `new` einer eigenen Klasse ohne Felder.
    let services: Retained<Services> = unsafe { msg_send![Services::alloc(), init] };
    // SAFETY: Haupt-Thread; der Empfänger wird absichtlich nie freigegeben.
    unsafe { NSApplication::sharedApplication(mtm).setServicesProvider(Some(&services)) };
    std::mem::forget(services);
}

/// Läuft die App als richtiges Programm und nicht über `cargo run`?
pub fn is_bundled() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

/// Hat macOS die App bei der Anmeldung selbst gestartet? Dann bleibt das Fenster zu.
pub fn started_at_login() -> bool {
    const PROPERTY: u32 = u32::from_be_bytes(*b"prdt");
    const LOGIN_ITEM: u32 = u32::from_be_bytes(*b"lgit");
    let event = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent();
    event.is_some_and(|e| {
        // SAFETY: Methode von NSAppleEventDescriptor; das Ergebnis darf null sein.
        let found: Option<Retained<NSAppleEventDescriptor>> =
            unsafe { msg_send![&*e, paramDescriptorForKeyword: PROPERTY] };
        found.is_some_and(|d| d.enumCodeValue() == LOGIN_ITEM)
    })
}

/// Hält macOS davon ab, die App im Hintergrund auszubremsen.
pub fn stay_awake_in_background() {
    use objc2_foundation::NSActivityOptions;
    let reason = NSString::from_str("Inbox");
    let token = NSProcessInfo::processInfo()
        .beginActivityWithOptions_reason(NSActivityOptions::UserInitiatedAllowingIdleSystemSleep, &reason);
    std::mem::forget(token);
}

/// Öffnet Adresse, Datei oder Ordner mit dem passenden Programm.
pub fn open(target: impl AsRef<OsStr>) {
    launch(&[], target.as_ref());
}

pub fn reveal(target: impl AsRef<OsStr>) {
    launch(&["-R"], target.as_ref());
}

fn launch(args: &[&str], target: &OsStr) {
    if let Err(e) = std::process::Command::new("/usr/bin/open").args(args).arg(target).spawn() {
        eprintln!("Öffnen: {e}");
    }
}
