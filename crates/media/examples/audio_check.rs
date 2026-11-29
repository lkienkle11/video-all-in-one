//! Plays a fixture with the silent audio output and prints what libmpv reports about its sound as
//! one JSON line. Used by `cargo xtask libmpv check-audio`; needs no speaker.

use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
use vaio_core::ports::player::VideoPlayer;
use vaio_media::player::MpvPlayer;

fn json(value: &Option<String>) -> String {
    match value {
        Some(text) => format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
        None => "null".to_owned(),
    }
}

fn main() {
    let Some(fixture) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: audio_check <video file with sound>");
        std::process::exit(2);
    };
    let mut player = match MpvPlayer::new(160, 120).and_then(|player| player.with_audio(false)) {
        Ok(player) => player,
        Err(error) => {
            eprintln!("cannot start the player: {error:?}");
            std::process::exit(1);
        }
    };
    let info = match player.load(&fixture) {
        Ok(info) => info,
        Err(error) => {
            eprintln!("cannot load {}: {error:?}", fixture.display());
            std::process::exit(1);
        }
    };
    player.play();
    let deadline = Instant::now() + Duration::from_secs(5);
    let report = loop {
        let report = player.audio_report().unwrap_or_default();
        if report.codec.is_some() || Instant::now() >= deadline {
            break report;
        }
        thread::sleep(Duration::from_millis(50));
    };
    player.pause();
    println!(
        "{{\"has_audio\":{},\"codec\":{},\"params\":{},\"output\":{},\"device\":{}}}",
        !info.audio.is_empty(),
        json(&report.codec),
        json(&report.params),
        json(&report.output),
        json(&report.device)
    );
}
