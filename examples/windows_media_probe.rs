//! Windows test-only client; never sends a transport command to another app.
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
fn main() -> Result<(), String> {
    use windows::{
        Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager,
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    };
    let fail = |e: windows::core::Error| e.to_string();
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(fail)?;
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() };
        }
    }
    let _a = Apartment;
    let cmd = std::env::args().nth(1).unwrap_or_else(|| "inspect".into());
    let manager = Manager::RequestAsync()
        .map_err(fail)?
        .join()
        .map_err(fail)?;
    let mut found = Vec::new();
    for session in manager.GetSessions().map_err(fail)? {
        let id = session.SourceAppUserModelId().map_err(fail)?;
        if !id
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("fioplayer")
        {
            continue;
        }
        let Ok(data) = session.TryGetMediaPropertiesAsync().and_then(|p| p.join()) else {
            continue;
        };
        if data.Title().map_err(fail)? == "Private playback" {
            found.push((session, id, data));
        }
    }
    if found.len() != 1 {
        if cmd == "inspect" {
            println!("{}", serde_json::json!({"private_sessions":found.len()}));
            return Ok(());
        }
        return Err(format!(
            "Expected one Fio privacy-safe test session, found {}",
            found.len()
        ));
    }
    let (session, id, data) = found.pop().unwrap();
    if cmd == "inspect" {
        let info = session.GetPlaybackInfo().map_err(fail)?;
        let buttons = info.Controls().map_err(fail)?;
        let current = manager.GetCurrentSession().ok().is_some_and(|s| {
            s.SourceAppUserModelId().is_ok_and(|other| other == id)
                && s.TryGetMediaPropertiesAsync()
                    .and_then(|p| p.join())
                    .is_ok_and(|p| p.Title().is_ok_and(|title| title == "Private playback"))
        });
        println!(
            "{}",
            serde_json::json!({
                "private_sessions":1,"title":data.Title().map_err(fail)?.to_string(),
                "artist":data.Artist().map_err(fail)?.to_string(),"album":data.AlbumTitle().map_err(fail)?.to_string(),
                "status": info.PlaybackStatus().map_err(fail)?.0,
                "current":current,"next":buttons.IsNextEnabled().map_err(fail)?,"previous":buttons.IsPreviousEnabled().map_err(fail)?,
                "can_play":buttons.IsPlayEnabled().map_err(fail)?,"can_pause":buttons.IsPauseEnabled().map_err(fail)?,
            })
        );
        return Ok(());
    }
    let request = match cmd.as_str() {
        "play" => session.TryPlayAsync(),
        "pause" => session.TryPauseAsync(),
        "toggle" => session.TryTogglePlayPauseAsync(),
        "next" => session.TrySkipNextAsync(),
        "previous" => session.TrySkipPreviousAsync(),
        "stop" => session.TryStopAsync(),
        _ => return Err("Unsupported probe action".into()),
    };
    if !request.map_err(fail)?.join().map_err(fail)? {
        return Err("The shell did not forward the test action.".into());
    }
    println!("{}", serde_json::json!({"forwarded":cmd}));
    Ok(())
}
