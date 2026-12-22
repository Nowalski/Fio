//! Files opened from Finder: double-click, Open With, or dropped on the Dock
//! icon. macOS sends these as an "open documents" Apple event instead of
//! command-line arguments, and GTK 3 doesn't handle it.
use super::ui::{Action, emit_action};
use std::{
    ffi::{CStr, CString, OsStr, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

type Id = *mut c_void;
type Sel = *const c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> u8;
    // Declared without arguments: each call casts it to its exact signature,
    // as Apple silicon requires.
    fn objc_msgSend();
}
#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}

/// `kCoreEventClass` "aevt", `kAEOpenDocuments` "odoc", `keyDirectObject`.
const CORE: u32 = u32::from_be_bytes(*b"aevt");
const OPEN: u32 = u32::from_be_bytes(*b"odoc");
const DIRECT: u32 = u32::from_be_bytes(*b"----");

fn sel(name: &CStr) -> Sel {
    unsafe { sel_registerName(name.as_ptr()) }
}
unsafe fn get(object: Id, name: &CStr) -> Id {
    unsafe {
        let send: unsafe extern "C" fn(Id, Sel) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, sel(name))
    }
}

/// The local files an event names. Messages to nil return nil or zero.
unsafe fn files(event: Id) -> Vec<PathBuf> {
    let mut found = Vec::new();
    unsafe {
        let param: unsafe extern "C" fn(Id, Sel, u32) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let at: unsafe extern "C" fn(Id, Sel, isize) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let count: unsafe extern "C" fn(Id, Sel) -> isize =
            std::mem::transmute(objc_msgSend as *const ());
        let list = param(event, sel(c"paramDescriptorForKeyword:"), DIRECT);
        // Descriptor lists count from 1.
        for i in 1..=count(list, sel(c"numberOfItems")).min(20_000) {
            let item = at(list, sel(c"descriptorAtIndex:"), i);
            let path =
                get(get(item, c"fileURLValue"), c"fileSystemRepresentation").cast::<c_char>();
            if !path.is_null() {
                let bytes = CStr::from_ptr(path).to_bytes();
                found.push(PathBuf::from(OsStr::from_bytes(bytes)));
            }
        }
    }
    found
}

unsafe extern "C" fn opened(_: Id, _: Sel, event: Id, _: Id) {
    let files = unsafe { files(event) };
    if !files.is_empty() {
        emit_action(Action::Files("open", files));
    }
}

/// Call once on the main thread, before the first events are read. Without
/// it Fio still opens; only files from Finder are missed.
pub fn listen() {
    unsafe {
        let name = CString::from(c"FioFinderFiles");
        let class = objc_allocateClassPair(objc_getClass(c"NSObject".as_ptr()), name.as_ptr(), 0);
        if class.is_null() {
            return;
        }
        let handler = sel(c"openDocuments:withReply:");
        class_addMethod(class, handler, opened as *const c_void, c"v@:@@".as_ptr());
        objc_registerClassPair(class);
        // Lives as long as Fio.
        let object = get(class, c"new");
        let manager = get(
            objc_getClass(c"NSAppleEventManager".as_ptr()),
            c"sharedAppleEventManager",
        );
        let set: unsafe extern "C" fn(Id, Sel, Id, Sel, u32, u32) =
            std::mem::transmute(objc_msgSend as *const ());
        set(
            manager,
            sel(c"setEventHandler:andSelector:forEventClass:andEventID:"),
            object,
            handler,
            CORE,
            OPEN,
        );
    }
}
