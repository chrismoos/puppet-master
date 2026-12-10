//! System notifications for session alerts, approval requests and security
//! notices while the window is in the background, as the dashboard's browser
//! notifications do. Clicking one opens what it names.

use std::sync::Mutex;

#[cfg(target_os = "linux")]
const APP_NAME: &str = "Puppet Master";

static CLICKS: Mutex<Option<futures::channel::mpsc::UnboundedSender<String>>> = Mutex::new(None);

/// What a clicked notification opens: a session or an approval.
#[derive(Debug, PartialEq, Eq)]
pub enum Target {
    Session(u64),
    Approval(String),
}

/// Reads a notification destination, `approval:<id>` or a session id.
pub fn target(destination: &str) -> Option<Target> {
    if let Some(id) = destination
        .strip_prefix("approval:")
        .filter(|id| !id.is_empty())
    {
        Some(Target::Approval(id.to_owned()))
    } else {
        destination.parse().ok().map(Target::Session)
    }
}

/// Posts a notification and reports a click on it to [`clicks`], returning
/// whether it was posted. Nothing is posted while the app is the active
/// application, which shows the in-app alert instead.
pub fn show(title: &str, body: &str, destination: String) -> bool {
    #[cfg(target_os = "macos")]
    return mac::show(title, body, &destination);
    #[cfg(target_os = "linux")]
    return linux::show(title, body, destination);
}

/// Sends a clicked notification's destination to [`clicks`].
fn clicked(destination: String) {
    if let Some(sender) = CLICKS.lock().unwrap().as_ref() {
        let _ = sender.unbounded_send(destination);
    }
}

/// A notification request identifier carrying its destination. `unique`
/// must differ for every post, across launches too, or the new notification
/// replaces an earlier one still in Notification Center.
#[cfg(any(target_os = "macos", test))]
fn request_identifier(destination: &str, unique: &str) -> String {
    format!("{unique}{SERIAL_SEPARATOR}{destination}")
}

/// The destination a request identifier carries.
#[cfg(any(target_os = "macos", test))]
fn request_destination(identifier: &str) -> Option<&str> {
    identifier
        .split_once(SERIAL_SEPARATOR)
        .map(|(_, destination)| destination)
}

#[cfg(any(target_os = "macos", test))]
const SERIAL_SEPARATOR: char = '/';

#[cfg(target_os = "linux")]
mod linux {
    /// The action a click on the notification body reports.
    const DEFAULT_ACTION: &str = "default";
    const OPEN_LABEL: &str = "Open";

    pub fn show(title: &str, body: &str, destination: String) -> bool {
        let (title, body) = (title.to_owned(), body.to_owned());
        std::thread::spawn(move || {
            let mut notification = notify_rust::Notification::new();
            notification
                .appname(super::APP_NAME)
                .summary(&title)
                .body(&body)
                .action(DEFAULT_ACTION, OPEN_LABEL);
            let Ok(handle) = notification.show() else {
                return;
            };
            handle.wait_for_action(|action| {
                if action == DEFAULT_ACTION {
                    super::clicked(destination);
                }
            });
        });
        true
    }
}

/// Posts through the User Notifications framework, which reports clicks to a
/// delegate, so a notification left in Notification Center costs nothing.
/// The framework needs an application bundle, so an unbundled run posts none.
#[cfg(target_os = "macos")]
mod mac {
    use std::sync::atomic::{AtomicU64, Ordering};

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{class, define_class, msg_send, AllocAnyThread};
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
        UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
        UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };

    static SERIAL: AtomicU64 = AtomicU64::new(0);

    /// The launch time in milliseconds, which keeps identifiers from this run
    /// apart from an earlier run's.
    fn launch() -> u128 {
        static LAUNCH: std::sync::OnceLock<u128> = std::sync::OnceLock::new();
        *LAUNCH.get_or_init(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_millis())
        })
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "PMNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                completion: &block2::DynBlock<dyn Fn()>,
            ) {
                if &*response.actionIdentifier() == unsafe { UNNotificationDefaultActionIdentifier }
                {
                    let identifier = response.notification().request().identifier().to_string();
                    if let Some(destination) = super::request_destination(&identifier) {
                        super::clicked(destination.to_owned());
                    }
                }
                completion.call(());
            }

            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                completion: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                completion.call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
            }
        }
    );

    /// The notification center, once its delegate is set and authorization
    /// has been asked for, or `None` outside an application bundle.
    fn center() -> Option<Retained<UNUserNotificationCenter>> {
        static INSTALL: std::sync::Once = std::sync::Once::new();
        NSBundle::mainBundle().bundleIdentifier()?;
        let center = UNUserNotificationCenter::currentNotificationCenter();
        INSTALL.call_once(|| {
            let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
            center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            // The center holds its delegate weakly and it must outlive the app.
            std::mem::forget(delegate);
            let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
            let done = block2::RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
            center.requestAuthorizationWithOptions_completionHandler(options, &done);
        });
        Some(center)
    }

    /// Sets the click delegate before the app finishes launching, so a click
    /// that launches the app is reported. Must be called on the main thread.
    pub fn install() {
        let _ = center();
    }

    pub fn show(title: &str, body: &str, destination: &str) -> bool {
        if app_active() {
            return false;
        }
        let Some(center) = center() else {
            return false;
        };
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let unique = format!("{}-{}", launch(), SERIAL.fetch_add(1, Ordering::Relaxed));
        let identifier = NSString::from_str(&super::request_identifier(destination, &unique));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &identifier,
            &content,
            None,
        );
        center.addNotificationRequest_withCompletionHandler(&request, None);
        true
    }

    /// Whether the app is the active application, asked of AppKit when posting
    /// rather than inferred from window focus events, which a dialog or a space
    /// change can leave out of step. Must be called on the main thread.
    fn app_active() -> bool {
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            if app.is_null() {
                return false;
            }
            let active: Bool = msg_send![app, isActive];
            active.as_bool()
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::install;

/// Clicked notifications, as their destinations.
pub fn clicks() -> impl futures::Stream<Item = String> {
    let (sender, receiver) = futures::channel::mpsc::unbounded();
    *CLICKS.lock().unwrap() = Some(sender);
    receiver
}

#[cfg(test)]
mod tests {
    use super::{request_destination, request_identifier, target, Target};

    #[test]
    fn request_identifiers_carry_their_destination_and_differ_per_post() {
        let first = request_identifier("approval:a/b", "100-1");
        let second = request_identifier("approval:a/b", "100-2");
        assert_ne!(first, second);
        assert_eq!(request_destination(&first), Some("approval:a/b"));
        assert_eq!(
            request_destination(&request_identifier("42", "100-3")),
            Some("42")
        );
        assert_eq!(request_destination("no-separator"), None);
    }

    #[test]
    fn destinations_name_a_session_or_an_approval() {
        assert_eq!(target("42"), Some(Target::Session(42)));
        assert_eq!(target("approval:abc"), Some(Target::Approval("abc".into())));
        assert_eq!(target("approval:"), None);
        assert_eq!(target(""), None);
    }
}
