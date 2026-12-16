//! Packaged, offline license viewer. Text comes from the same payload shipped
//! beside the player; the view never launches another application.
use super::*;
use std::io::Read;
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Tab {
    #[default]
    Fio,
    Notices,
}
impl Tab {
    pub fn file(self) -> &'static str {
        match self {
            Self::Fio => "LICENSE",
            Self::Notices => "THIRD_PARTY.md",
        }
    }
}
pub(super) unsafe fn create(parent: HWND, module: HINSTANCE) {
    let view = CreateWindowExW(
        WS_EX_CLIENTEDGE,
        w!("EDIT"),
        w!(""),
        WS_CHILD
            | WS_TABSTOP
            | WS_VSCROLL
            | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | ES_NOHIDESEL) as u32,
        0,
        0,
        1,
        1,
        parent,
        LEGAL_TEXT as _,
        module,
        null(),
    );
    SetWindowTheme(view, w!("DarkMode_Explorer"), null());
    SendMessageW(view, EM_SETLIMITTEXT, 524_288, 0);
    SendMessageW(view, EM_SETMARGINS, 3, ((8 << 16) | 8) as isize);
}
fn read_file(tab: Tab) -> Option<String> {
    let path = std::env::current_exe().ok()?.with_file_name(tab.file());
    let mut data = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(524_289)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > 524_288 {
        return None;
    }
    String::from_utf8(data).ok()
}
impl App {
    pub(super) fn select_license(&mut self, tab: Tab) {
        self.legal_tab = tab;
        let contents = read_file(tab).unwrap_or_else(|| {
            format!("This package doesn't contain readable {} text. Re-extract the complete portable archive or use the matching installation.", tab.file())
        });
        // EDIT needs CRLF for visual line breaks. No content is abbreviated,
        // rewritten, rendered as HTML, or launched from an untrusted path.
        let text = contents.replace("\r\n", "\n").replace('\n', "\r\n");
        unsafe {
            let edit = self.ctrl(LEGAL_TEXT);
            SetWindowTextW(edit, wide(&text).as_ptr());
            SendMessageW(edit, EM_SETSEL, 0, 0);
            SendMessageW(edit, EM_SCROLLCARET, 0, 0);
        }
        self.layout_tool();
    }
}
