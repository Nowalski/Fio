//! Toasts are painted, so screen readers would never hear them. Each one is
//! also written to an off-window label marked as a polite UI Automation live
//! region, which Narrator and NVDA read without moving focus.
use crate::chrome::wide;
use std::{cell::Cell, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        UI::{Accessibility::NotifyWinEvent, WindowsAndMessaging::*},
    },
    w,
};

thread_local! {
    static LABEL: Cell<HWND> = const { Cell::new(null_mut()) };
}

/// Hands `text` to assistive technology, politely.
pub(super) fn say(parent: HWND, text: &str) {
    unsafe {
        let mut label = LABEL.get();
        if label.is_null() || IsWindow(label) == 0 {
            label = CreateWindowExW(
                0,
                w!("STATIC"),
                null_mut(),
                WS_CHILD | WS_VISIBLE,
                -16,
                -16,
                1,
                1,
                parent,
                null_mut(),
                null_mut(),
                null_mut(),
            );
            if label.is_null() {
                return;
            }
            polite(label);
            LABEL.set(label);
        }
        SetWindowTextW(label, wide(text).as_ptr());
        NotifyWinEvent(
            EVENT_OBJECT_LIVEREGIONCHANGED,
            label,
            OBJID_CLIENT,
            CHILDID_SELF as i32,
        );
    }
}

/// Gives a control with a painted heading its accessible name.
pub(super) fn name(control: HWND, text: &str) {
    use windows::{
        Win32::{
            Foundation::HWND as Hwnd,
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            UI::Accessibility::{CAccPropServices, IAccPropServices, PROPID_ACC_NAME},
        },
        core::PCWSTR,
    };
    let text = wide(text);
    unsafe {
        if let Ok(props) =
            CoCreateInstance::<_, IAccPropServices>(&CAccPropServices, None, CLSCTX_INPROC_SERVER)
        {
            let _ = props.SetHwndPropStr(
                Hwnd(control),
                OBJID_CLIENT as u32,
                CHILDID_SELF,
                PROPID_ACC_NAME,
                PCWSTR(text.as_ptr()),
            );
        }
    }
}

fn polite(label: HWND) {
    use windows::Win32::{
        Foundation::HWND as Hwnd,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Variant::VARIANT,
        },
        UI::Accessibility::{
            CAccPropServices, IAccPropServices, LiveSetting_Property_GUID, Polite,
        },
    };
    unsafe {
        if let Ok(props) =
            CoCreateInstance::<_, IAccPropServices>(&CAccPropServices, None, CLSCTX_INPROC_SERVER)
        {
            let _ = props.SetHwndProp(
                Hwnd(label),
                OBJID_CLIENT as u32,
                CHILDID_SELF,
                LiveSetting_Property_GUID,
                &VARIANT::from(Polite.0),
            );
        }
    }
}
