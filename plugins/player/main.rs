//! Control only the SMTC session shown on the host's player card.
use windows::{
    Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager,
    Win32::System::WinRT::*, core::Result,
};
fn execute(op: &str, source: &str) -> Result<bool> {
    if !matches!(op, "prev" | "toggle" | "next") || source.is_empty() {
        return Ok(false);
    }
    let manager = Manager::RequestAsync()?.join()?;
    let sessions = manager.GetSessions()?;
    let mut selected = manager
        .GetCurrentSession()
        .ok()
        .filter(|s| s.SourceAppUserModelId().is_ok_and(|id| id == source));
    for i in 0..sessions.Size()? {
        let session = sessions.GetAt(i)?;
        if session.SourceAppUserModelId()? != source {
            continue;
        }
        let playing=session.GetPlaybackInfo()?.PlaybackStatus()?==windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        if selected.is_none() || playing {
            selected = Some(session);
        }
        if playing {
            break;
        }
    }
    let Some(session) = selected else {
        return Ok(false);
    };
    match op {
        "prev" => session.TrySkipPreviousAsync()?.join(),
        "next" => session.TrySkipNextAsync()?.join(),
        _ => session.TryTogglePlayPauseAsync()?.join(),
    }
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(cmd), Some(source)) = (args.next(), args.next()) else {
        return Ok(());
    };
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let result = execute(&cmd, &source);
    unsafe {
        RoUninitialize();
    }
    if !result? {
        std::process::exit(2);
    }
    Ok(())
}
#[test]
fn reject_missing_or_unrecognized_target() {
    assert!(!execute("toggle", "").unwrap());
    assert!(!execute("unknown", "music").unwrap());
}
