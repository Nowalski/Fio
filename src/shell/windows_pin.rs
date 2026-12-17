//! Session-only z-order control of the Win32 player window. The mpv
//! video host remains embedded; it never receives an ontop/fullscreen command.
use super::*;

pub(super) fn set(hwnd: HWND, enabled: bool) -> bool {
    !hwnd.is_null()
        && unsafe {
            SetWindowPos(
                hwnd,
                if enabled {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                },
                0,
                0,
                0,
                0,
                // Let Windows move its owned-window group together.
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            ) != 0
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_owner_and_owned_popup_join_and_leave_topmost_group() {
        struct Window(HWND);
        impl Drop for Window {
            fn drop(&mut self) {
                unsafe { DestroyWindow(self.0) };
            }
        }
        let create = |owner| {
            let window = Window(unsafe {
                CreateWindowExW(
                    0,
                    w!("STATIC"),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    64,
                    64,
                    owner,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                )
            });
            assert!(!window.0.is_null());
            window
        };
        let topmost = |h| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0 };
        let owner = create(null_mut());
        let tool = create(owner.0);
        let unrelated = create(null_mut());
        assert!(!topmost(owner.0) && !topmost(tool.0) && !topmost(unrelated.0));
        assert!(set(owner.0, true));
        assert!(topmost(owner.0) && topmost(tool.0) && !topmost(unrelated.0));
        assert!(set(owner.0, false));
        assert!(!topmost(owner.0) && !topmost(tool.0) && !topmost(unrelated.0));
        assert!(set(tool.0, true));
        assert!(!topmost(owner.0) && topmost(tool.0) && !topmost(unrelated.0));
        assert!(!set(null_mut(), true));
    }
}
