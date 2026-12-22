//! 接收 Finder / `open` 发来的文件。
//!
//! winit 占用了 `NSApplicationDelegate`，而且启动时的打开文件事件发生在 eframe
//! 创建应用之前。这里直接向 `NSAppleEventManager` 登记 `odoc` 处理函数，把路径
//! 先存起来，等窗口起来后再打开。

use std::path::PathBuf;
use std::sync::Mutex;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, DeclaredClass, declare_class, msg_send, msg_send_id, mutability, sel};
use objc2_app_kit::{NSApplication, NSApplicationWillFinishLaunchingNotification};
use objc2_foundation::{
    MainThreadMarker, NSAppleEventDescriptor, NSAppleEventManager, NSNotification,
    NSNotificationCenter, NSObject, NSObjectProtocol,
};

const KEY_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const TYPE_FILE_URL: u32 = u32::from_be_bytes(*b"furl");
const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const OPEN_DOCUMENTS_EVENT: u32 = u32::from_be_bytes(*b"odoc");

static PENDING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static CONTEXT: Mutex<Option<eframe::egui::Context>> = Mutex::new(None);

declare_class!(
    struct OpenDocumentsHandler;

    unsafe impl ClassType for OpenDocumentsHandler {
        type Super = NSObject;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "PicViewerOpenDocumentsHandler";
    }

    impl DeclaredClass for OpenDocumentsHandler {
        type Ivars = ();
    }

    unsafe impl NSObjectProtocol for OpenDocumentsHandler {}

    unsafe impl OpenDocumentsHandler {
        #[method(handleOpenDocuments:withReplyEvent:)]
        fn handle_open_documents(
            &self,
            event: &NSAppleEventDescriptor,
            _reply: &NSAppleEventDescriptor,
        ) {
            enqueue_paths(paths_from_open_event(event));
        }

        #[method(handleLaunch:)]
        fn handle_launch(&self, _notification: &NSNotification) {
            // NSApplication 启动时可能换掉默认处理函数，这里再登记一次。
            install_apple_event_handler(self);
        }
    }
);

/// 在进入 eframe 事件循环之前调用。
pub fn install() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    let _app = NSApplication::sharedApplication(mtm);
    let handler: Retained<OpenDocumentsHandler> = unsafe {
        let this = mtm.alloc().set_ivars(());
        msg_send_id![super(this), init]
    };

    install_apple_event_handler(&handler);
    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            &handler,
            sel!(handleLaunch:),
            Some(NSApplicationWillFinishLaunchingNotification),
            None,
        );
    }

    // 处理函数要一直活到进程结束。
    std::mem::forget(handler);
}

pub fn attach_context(ctx: &eframe::egui::Context) {
    *CONTEXT.lock().expect("macos open context") = Some(ctx.clone());
}

pub fn take_pending() -> Vec<PathBuf> {
    std::mem::take(&mut *PENDING.lock().expect("macos open pending"))
}

fn install_apple_event_handler(handler: &OpenDocumentsHandler) {
    unsafe {
        let manager = NSAppleEventManager::sharedAppleEventManager();
        let _: () = msg_send![
            &*manager,
            setEventHandler: handler as &AnyObject,
            andSelector: sel!(handleOpenDocuments:withReplyEvent:),
            forEventClass: CORE_EVENT_CLASS,
            andEventID: OPEN_DOCUMENTS_EVENT
        ];
    }
}

fn paths_from_open_event(event: &NSAppleEventDescriptor) -> Vec<PathBuf> {
    let list: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send_id![event, paramDescriptorForKeyword: KEY_DIRECT_OBJECT] };
    let Some(list) = list else {
        return Vec::new();
    };

    let count = unsafe { list.numberOfItems() };
    if count <= 0 {
        return path_from_descriptor(&list).into_iter().collect();
    }

    let mut paths = Vec::new();
    for index in 1..=count {
        if let Some(item) = unsafe { list.descriptorAtIndex(index) }
            && let Some(path) = path_from_descriptor(&item)
        {
            paths.push(path);
        }
    }
    paths
}

fn path_from_descriptor(descriptor: &NSAppleEventDescriptor) -> Option<PathBuf> {
    let coerced: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send_id![descriptor, coerceToDescriptorType: TYPE_FILE_URL] };
    let descriptor = coerced.as_deref().unwrap_or(descriptor);
    if let Some(url) = unsafe { descriptor.fileURLValue() }
        && unsafe { url.isFileURL() }
        && let Some(path) = unsafe { url.path() }
    {
        return Some(PathBuf::from(path.to_string()));
    }
    let path = unsafe { descriptor.stringValue() }?;
    Some(PathBuf::from(path.to_string()))
}

fn enqueue_paths(paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    PENDING
        .lock()
        .expect("macos open pending")
        .extend(paths);
    if let Some(ctx) = CONTEXT.lock().expect("macos open context").as_ref() {
        ctx.request_repaint();
    }
}
