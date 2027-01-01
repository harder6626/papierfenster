//! Mitteilungen von macOS. Ohne fertige App oder ohne Erlaubnis passiert einfach nichts.

use std::sync::{Arc, OnceLock};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use crate::backend::Backend;
use crate::mac;
use crate::shell::Route;

static BACKEND: OnceLock<Arc<Backend>> = OnceLock::new();

define_class!(
    // SAFETY: NSObject stellt keine Bedingungen an Unterklassen.
    #[unsafe(super(NSObject))]
    #[name = "PapierfensterMitteilungen"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            let id = response.notification().request().identifier().to_string();
            let document = id.strip_prefix("dokument-").and_then(|id| id.parse().ok());
            mac::show_window();
            if let Some(backend) = BACKEND.get() {
                backend.run(move |app| app.go(document.map_or(Route::Uploads, Route::Document)));
            }
            done.call(());
        }
    }
);

/// Bereitet Mitteilungen vor und fragt beim ersten Mal um Erlaubnis.
pub fn install(backend: &Arc<Backend>) {
    if !mac::is_bundled() || BACKEND.set(backend.clone()).is_err() {
        return;
    }
    // SAFETY: gewöhnliches `new` einer eigenen Klasse ohne Felder; lebt bis zum Programmende.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    let center = UNUserNotificationCenter::currentNotificationCenter();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    std::mem::forget(delegate);
    let answer = RcBlock::new(|_: objc2::runtime::Bool, error: *mut NSError| {
        // SAFETY: null oder ein gültiger Fehler.
        if let Some(e) = unsafe { error.as_ref() } {
            eprintln!("Mitteilungen: {}", e.localizedDescription());
        }
    });
    let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
    center.requestAuthorizationWithOptions_completionHandler(options, &answer);
}

/// Zeigt eine Mitteilung; ein Klick öffnet das Dokument oder die Übertragungen.
pub fn show(title: &str, text: &str, document: Option<u64>) {
    if BACKEND.get().is_none() {
        return;
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(text));
    let id = match document {
        Some(id) => format!("dokument-{id}"),
        None => format!("papierfenster-{}", crate::dates::now()),
    };
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&id),
        &content,
        None,
    );
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, None);
}
