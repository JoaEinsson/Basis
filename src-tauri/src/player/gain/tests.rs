use super::*;
use crate::library::{scanner::scan_library, service::open_library};
use std::{cell::Cell, fs};

#[test]
fn cue_waveform_stops_at_the_first_frame_of_the_next_chapter() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("split.wav");
    let mut data = signal(16384.);
    data[44..44 + 2 * 48 * 713].fill(0);
    fs::write(&file, data).unwrap();
    let read = |start, end| {
        voxio::Waveform::generate_range(
            file.to_str().unwrap(),
            &Default::default(),
            Some((start, end)),
        )
        .unwrap()
    };
    let quiet = read(177, Some(713));
    let loud = read(713, None);
    assert_eq!(quiet.duration.as_millis(), 536);
    assert_eq!(loud.duration.as_millis(), 1287);
    assert!(quiet.bins.iter().all(|&v| v == 0.));
    assert!(loud.bins.iter().any(|&v| v > 0.001));
}
#[test]
#[ignore = "requires a desktop audio output"]
fn real_cue_seek_and_transition() {
    use crate::player::audio_engine::{
        AudioEngine, AudioEngineEvent, EngineStartReason, VoxioEngine,
    };
    let (_dir, lib) = library();
    let file = lib.root.join("a.wav");
    let engine = VoxioEngine::open().unwrap();
    engine.set_volume(0.001).unwrap();
    engine
        .load_range(&file, 0., Some((100, Some(1300))))
        .unwrap();
    let mut first = false;
    for _ in 0..70 {
        match engine.receive_event(std::time::Duration::from_millis(60)) {
            Some(AudioEngineEvent::TrackStarted {
                duration_ms,
                reason: EngineStartReason::Play,
            }) => {
                assert!((duration_ms - 1200.).abs() < 1.);
                first = true;
                engine.prime_range(Some(&file), Some((1300, None))).unwrap();
                engine.seek(0.35).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(110));
                let pos = engine.state().unwrap().position_ms;
                assert!((350.0..650.0).contains(&pos), "relative seek at {pos}");
            }
            Some(AudioEngineEvent::TrackStarted {
                duration_ms,
                reason: EngineStartReason::Gapless,
            }) => {
                assert!(first);
                assert!((duration_ms - 700.).abs() < 1.);
                engine.stop().unwrap();
                return;
            }
            Some(AudioEngineEvent::Error { message, .. }) => panic!("{message}"),
            _ => {}
        }
    }
    panic!("missing chapter transition");
}

#[test]
#[ignore = "requires a desktop audio output"]
fn real_cue_transition_between_recordings() {
    use crate::player::audio_engine::{
        AudioEngine, AudioEngineEvent, EngineStartReason, VoxioEngine,
    };
    let (_dir, lib) = library();
    let engine = VoxioEngine::open().unwrap();
    engine.set_volume(0.).unwrap();
    engine
        .load_range(&lib.root.join("a.wav"), 0., Some((800, None)))
        .unwrap();
    let mut primed = false;
    for _ in 0..80 {
        match engine.receive_event(std::time::Duration::from_millis(60)) {
            Some(AudioEngineEvent::TrackStarted {
                duration_ms,
                reason: EngineStartReason::Play,
            }) => {
                assert!((duration_ms - 1200.).abs() < 1.);
                engine
                    .prime_range(Some(&lib.root.join("b.wav")), Some((0, Some(600))))
                    .unwrap();
                primed = true;
            }
            Some(AudioEngineEvent::TrackStarted {
                duration_ms,
                reason: EngineStartReason::Gapless,
            }) => {
                assert!(primed);
                assert!((duration_ms - 600.).abs() < 1.);
                engine.stop().unwrap();
                return;
            }
            Some(AudioEngineEvent::Error { message, .. }) => panic!("{message}"),
            _ => {}
        }
    }
    panic!("missing transition to the next recording");
}

fn signal(amplitude: f64) -> Vec<u8> {
    let rate = 48000u32;
    let count = rate * 2;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + count * 2).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 2).to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend((count * 2).to_le_bytes());
    for i in 0..count {
        let s =
            (amplitude * (1000.0 * std::f64::consts::TAU * i as f64 / rate as f64).sin()) as i16;
        bytes.extend(s.to_le_bytes());
    }
    bytes
}
fn library() -> (tempfile::TempDir, ActiveLibrary) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("music");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("a.wav"), signal(16384.)).unwrap();
    fs::write(root.join("b.wav"), signal(8192.)).unwrap();
    let lib = open_library(root, &dir.path().join("data"), &dir.path().join("cache")).unwrap();
    scan_library(
        &lib.root,
        lib.summary.library_id,
        &lib.database,
        &lib.artwork_cache_dir,
        |_| {},
    )
    .unwrap();
    lib.database
        .connect()
        .unwrap()
        .execute("UPDATE tracks SET album_key='test'", [])
        .unwrap();
    (dir, lib)
}
#[test]
fn track_album_cancel_cache_and_invalidation() {
    let (_dir, lib) = library();
    let read = lookup(lib.root.clone(), lib.database.clone());
    let path = lib.root.join("a.wav").canonicalize().unwrap();
    let a = path.to_str().unwrap();
    let n = Cell::new(0);
    analyze(&lib, &|| n.get() > 0, |p| n.set(p.processed)).unwrap();
    assert_eq!(n.get(), 1);
    assert!(read(a).is_none());
    let count = Cell::new(0);
    analyze(&lib, &|| false, |p| count.set(p.analyzed)).unwrap();
    assert_eq!(count.get(), 2);
    let first = read(a).unwrap();
    let second = read(path.with_file_name("b.wav").to_str().unwrap()).unwrap();
    assert!((first.track_gain_db.unwrap() + 9.).abs() < 0.2);
    assert!((second.track_gain_db.unwrap() - first.track_gain_db.unwrap() - 6.).abs() < 0.15);
    assert_eq!(first.album_gain_db, second.album_gain_db);
    assert!(
        first.album_gain_db > first.track_gain_db && first.album_gain_db < second.track_gain_db
    );
    assert_eq!(first.album_peak, Some(0.5));
    assert_eq!(second.track_peak, Some(0.25));
    assert_eq!(fs::read(a).unwrap(), signal(16384.));
    analyze(&lib, &|| false, |p| count.set(p.analyzed)).unwrap();
    assert_eq!(count.get(), 0);
    lib.database
        .connect()
        .unwrap()
        .execute(
            "UPDATE tracks SET mtime_ns=mtime_ns+1 WHERE rel_path='b.wav'",
            [],
        )
        .unwrap();
    assert!(read(a).is_none());
}
#[test]
fn bad_audio_cannot_affect_another_tracks_gain() {
    let (_dir, lib) = library();
    fs::write(lib.root.join("b.wav"), b"invalid").unwrap();
    let failed = Cell::new(0);
    analyze(&lib, &|| false, |p| failed.set(p.failed)).unwrap();
    assert_eq!(failed.get(), 1);
    let read = lookup(lib.root.clone(), lib.database);
    let good = read(
        lib.root
            .join("a.wav")
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .unwrap();
    assert!(good.track_gain_db.is_some() && good.album_gain_db.is_none());
}
#[test]
#[ignore = "requires a desktop audio output"]
fn real_output_gain() {
    use crate::player::{
        audio_engine::{AudioEngine, VoxioEngine},
        sound::{Level, Sound},
    };
    let (_dir, lib) = library();
    analyze(&lib, &|| false, |_| {}).unwrap();
    let sound = Sound {
        replay_gain: Level::Track,
        ..Default::default()
    };
    let engine =
        VoxioEngine::with_sound(&sound, Some(lookup(lib.root.clone(), lib.database))).unwrap();
    engine.set_volume(0.001).unwrap();
    engine
        .load_and_play(&lib.root.join("a.wav").canonicalize().unwrap(), 0.)
        .unwrap();
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        if let Some(gain) = engine.details(&sound).unwrap().and_then(|d| d.gain_db) {
            if (gain + 9.).abs() < 0.2 {
                engine.stop().unwrap();
                return;
            }
        }
    }
    panic!("missing measured gain on active stream");
}
