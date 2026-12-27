//! Native Explorer pickers with a local-filesystem contract.
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::Shell::{Common::COMDLG_FILTERSPEC, *},
    },
    core::{PCWSTR, w},
};
pub enum Pick {
    Media,
    Folder,
    Caption,
    Audio,
    Comparison,
    Queue,
    SceneMarkers,
    WhisperProgram,
    WhisperModel,
    ExportSrt,
}
pub fn pick(parent: usize, mode: Pick) -> windows::core::Result<Vec<PathBuf>> {
    unsafe {
        if matches!(mode, Pick::ExportSrt) {
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(
                dialog.GetOptions()?
                    | FOS_FORCEFILESYSTEM
                    | FOS_OVERWRITEPROMPT
                    | FOS_DONTADDTORECENT
                    | FOS_NOCHANGEDIR,
            )?;
            dialog.SetTitle(w!("Save generated subtitles"))?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: w!("SubRip subtitles"),
                pszSpec: w!("*.srt"),
            }])?;
            dialog.SetDefaultExtension(w!("srt"))?;
            dialog.SetFileName(w!("Subtitles.srt"))?;
            if let Err(err) = dialog.Show(Some(HWND(parent as _))) {
                if err.code().0 as u32 == 0x800704C7 {
                    return Ok(vec![]);
                }
                return Err(err);
            }
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.as_ptr().cast()));
            return Ok(vec![PathBuf::from(path?)]);
        }
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()?
            | FOS_FORCEFILESYSTEM
            | FOS_FILEMUSTEXIST
            | FOS_DONTADDTORECENT
            | FOS_NOCHANGEDIR;
        let filter = |kinds: &[&[&str]]| -> Vec<u16> {
            let all: Vec<_> = kinds
                .iter()
                .flat_map(|kind| kind.iter())
                .map(|x| format!("*.{x}"))
                .collect();
            all.join(";").encode_utf16().chain([0]).collect()
        };
        let audio = filter(&[crate::media::AUDIO]);
        let video = filter(&[crate::media::VIDEO]);
        let mut media = filter(&[
            crate::media::VIDEO,
            crate::media::AUDIO,
            crate::media::PICTURES,
            crate::media::LISTS,
        ]);
        let (title, name, pattern) = match mode {
            Pick::ExportSrt => unreachable!(),
            Pick::Media => {
                options |= FOS_ALLOWMULTISELECT;
                media.pop();
                media.extend(";*.fioqueue\0".encode_utf16());
                (
                    w!("Open video, music, pictures or playlists"),
                    w!("Media and local playlists"),
                    PCWSTR(media.as_ptr()),
                )
            }
            Pick::Folder => {
                options |= FOS_PICKFOLDERS;
                (w!("Open a folder"), PCWSTR::null(), PCWSTR::null())
            }
            Pick::Caption => (
                w!("Load subtitles"),
                w!("Subtitles"),
                w!("*.srt;*.ass;*.ssa;*.vtt;*.sup;*.idx;*.smi;*.sami;*.scc;*.ttml"),
            ),
            Pick::Audio => (
                w!("Add a separate audio track"),
                w!("Audio files"),
                PCWSTR(audio.as_ptr()),
            ),
            Pick::SceneMarkers => (
                w!("Import local scene markers"),
                w!("Fio scene markers"),
                w!("*.fio-scenes.json;*.json"),
            ),
            Pick::Queue => (w!("Load a Fio queue"), w!("Fio queue"), w!("*.fioqueue")),
            Pick::WhisperProgram => (
                w!("Choose whisper-cli.exe from whisper.cpp"),
                w!("whisper.cpp program"),
                w!("whisper-cli.exe;*.exe"),
            ),
            Pick::WhisperModel => (
                w!("Choose a whisper.cpp model"),
                w!("whisper.cpp models"),
                w!("ggml-*.bin;*.bin"),
            ),
            Pick::Comparison => (
                w!("Compare against this file"),
                w!("Video"),
                PCWSTR(video.as_ptr()),
            ),
        };
        dialog.SetOptions(options)?;
        dialog.SetTitle(title)?;
        if !pattern.is_null() {
            let primary = COMDLG_FILTERSPEC {
                pszName: name,
                pszSpec: pattern,
            };
            if matches!(mode, Pick::Media | Pick::Comparison) {
                dialog.SetFileTypes(&[
                    primary,
                    COMDLG_FILTERSPEC {
                        pszName: w!("All files"),
                        pszSpec: w!("*.*"),
                    },
                ])?;
            } else {
                dialog.SetFileTypes(&[primary])?;
            }
        }
        if let Err(err) = dialog.Show(Some(HWND(parent as _))) {
            if err.code().0 as u32 == 0x800704C7 {
                return Ok(vec![]);
            }
            return Err(err);
        }
        let items = dialog.GetResults()?;
        let mut paths = vec![];
        for i in 0..items.GetCount()? {
            let name = items.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.as_ptr().cast()));
            if let Ok(s) = path {
                paths.push(PathBuf::from(s));
            }
        }
        Ok(paths)
    }
}
