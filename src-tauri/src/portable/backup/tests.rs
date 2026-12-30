use super::*;
use crate::{
    domain::{
        history::{EventTrack, HistoryEvent, HistoryEventType, HistoryPayload},
        playlist::{PlaylistDraft, StaticPlaylistItem, TrackHint},
    },
    library::{
        scanner::scan_library,
        service::{open_library, reopen_library},
    },
    local_settings::remember_library_root,
    portable::workspace::ensure_workspace,
};

fn fixture() -> (tempfile::TempDir, ActiveLibrary) {
    let d = tempfile::tempdir().unwrap();
    let music = d.path().join("music");
    fs::create_dir(&music).unwrap();
    let library = open_library(music, &d.path().join("data"), &d.path().join("cache")).unwrap();
    (d, library)
}

#[test]
fn round_trip_preserves_history_playlist_and_audio_and_can_be_undone() {
    let (d, library) = fixture();
    let root = &library.root;
    let id = library.summary.library_id;
    let audio = root.join("song.flac");
    fs::write(&audio, b"untouched").unwrap();
    let hint = TrackHint {
        title: Some("Song".into()),
        artist: Some("Band".into()),
        album: Some("Album".into()),
        duration_ms: Some(123000.),
        disc_no: Some(1),
        track_no: Some(2),
    };
    let item = StaticPlaylistItem {
        cue_ms: None,
        cue_end_ms: None,
        path: "song.flac".into(),
        hint: hint.clone(),
    };
    let list = playlists::create_playlist(
        root,
        PlaylistDraft::Static {
            name: "Mix".into(),
            items: vec![item.clone(), item],
        },
    )
    .unwrap();
    events::append_event(
        root,
        Uuid::new_v4(),
        HistoryEvent {
            id: Uuid::new_v4(),
            ts: "2026-08-30T22:00:00Z".into(),
            event_type: HistoryEventType::FavoriteSet,
            track: EventTrack {
                path: "song.flac".into(),
                hint,
            },
            payload: HistoryPayload::Favorite { value: true },
        },
    )
    .unwrap();
    let copy = create(root, id, d.path()).unwrap();
    assert!(!copy.join("song.flac").exists());
    assert_eq!(fs::read_dir(&copy).unwrap().count(), 2);
    assert_eq!(check(&library).unwrap().files, 4);
    playlists::delete_playlist(root, list.id()).unwrap();
    let saved = restore(root, id, &copy).unwrap();
    assert_eq!(
        playlists::load_playlists(root).unwrap().playlists,
        vec![list]
    );
    assert_eq!(events::visit_events(root, |_, _| Ok(())).unwrap().0, 1);
    restore(root, id, &saved).unwrap();
    assert!(playlists::load_playlists(root)
        .unwrap()
        .playlists
        .is_empty());
    assert_eq!(fs::read(&audio).unwrap(), b"untouched");
    assert_eq!(
        scan_library(
            root,
            id,
            &library.database,
            &library.artwork_cache_dir,
            |_| {}
        )
        .unwrap()
        .discovered,
        1
    );
    let report = check(&library).unwrap();
    assert_eq!(report.scan_failures, 1);
    assert_eq!(report.issues, vec!["song.flac"]);
}

#[test]
fn rejects_changed_foreign_or_unsafe_snapshots_without_changing_the_library() {
    let (d, library) = fixture();
    let root = &library.root;
    let id = library.summary.library_id;
    let other = Uuid::new_v4();
    let copy = create(root, id, d.path()).unwrap();
    assert!(create(root, id, root).is_err());
    let workspace = root.join(".musiclib/workspace.json");
    let original = fs::read(&workspace).unwrap();
    let mut index: Snapshot = read_json(&copy.join(INDEX), "test", 4096).unwrap();
    index.library = other;
    write_atomic_json(&copy.join(INDEX), &index).unwrap();
    assert_eq!(restore(root, id, &copy).unwrap_err(), FOREIGN);
    index.library = id;
    write_atomic_json(&copy.join(INDEX), &index).unwrap();
    let (_, selected) = selected_backup(root, id, &copy).unwrap();
    index.digest = "different".into();
    write_atomic_json(&copy.join(INDEX), &index).unwrap();
    assert_eq!(
        restore_selected(root, &copy, &selected).unwrap_err(),
        "The backup changed. Choose it again."
    );
    write_atomic_json(&copy.join(INDEX), &selected).unwrap();
    let mut edited = ensure_workspace(&copy).unwrap();
    edited.default_view = "builtin:albums".into();
    write_atomic_json(&copy.join(".musiclib/workspace.json"), &edited).unwrap();
    assert_eq!(restore(root, id, &copy).unwrap_err(), BAD_COPY);
    let extra = copy.join(".musiclib/unsafe.mp3");
    fs::write(&extra, b"bytes").unwrap();
    assert!(restore(root, id, &copy).is_err());
    assert_eq!(fs::read(workspace).unwrap(), original);
    assert_eq!(fs::read(extra).unwrap(), b"bytes");
    for bad in [
        "..",
        "bad:stream",
        "..\\other",
        "NUL.json",
        "a. ",
        "com1.lrc",
    ] {
        assert!(!safe_name(bad));
    }
}

#[test]
fn checks_data_even_with_an_intact_digest_and_preserves_broken_files() {
    let (d, library) = fixture();
    let root = &library.root;
    let id = library.summary.library_id;
    let copy = create(root, id, d.path()).unwrap();
    let workspace = root.join(".musiclib/workspace.json");
    fs::write(&workspace, b"broken").unwrap();
    let torn = format!("events/{}.jsonl", Uuid::new_v4());
    fs::write(root.join(".musiclib").join(&torn), b"{").unwrap();
    let results = check(&library).unwrap();
    assert!(results.issues.iter().any(|v| v == "workspace.json"));
    assert!(results.issues.iter().any(|v| v == &format!("{torn}:1")));
    assert!(create(root, id, d.path()).is_err());
    let saved = restore(root, id, &copy).unwrap();
    assert_eq!(
        fs::read(saved.join(".musiclib/workspace.json")).unwrap(),
        b"broken"
    );
    assert!(check(&library).unwrap().issues.is_empty());
    assert!(!saved.join(INDEX).exists());
    let path = copy.join(".musiclib/workspace.json");
    let mut future = ensure_workspace(&copy).unwrap();
    future.schema_version = 99;
    write_atomic_json(&path, &future).unwrap();
    let computed = snapshot(&copy, id, &inventory(&copy, false).unwrap(), None).unwrap();
    write_atomic_json(&copy.join(INDEX), &computed).unwrap();
    assert_eq!(restore(root, id, &copy).unwrap_err(), BAD_COPY);
    assert_eq!(ensure_workspace(root).unwrap().schema_version, 1);
}

#[test]
fn interrupted_exchange_recovers_on_reopen_only_for_the_saved_id() {
    let (d, library) = fixture();
    let root = &library.root;
    let id = library.summary.library_id;
    let data = d.path().join("data");
    remember_library_root(&data, root, id).unwrap();
    let pending = saved_state(root, id).unwrap();
    let state = root.join(MUSICLIB_DIRECTORY);
    fs::rename(&state, pending.join(MUSICLIB_DIRECTORY)).unwrap();
    assert!(recover(root, Some(Uuid::new_v4())).is_err());
    assert!(!state.exists());
    let active = reopen_library(root.to_str().unwrap(), &data, &d.path().join("cache")).unwrap();
    assert_eq!(active.summary.library_id, id);
    assert!(check(&active).unwrap().issues.is_empty());
    let copy = create(root, id, d.path()).unwrap();
    let saved = restore(root, id, &copy).unwrap();
    fs::rename(saved, &pending).unwrap();
    recover(root, Some(id)).unwrap();
    assert!(pending.join(MUSICLIB_DIRECTORY).is_dir());
    assert!(check(&active).unwrap().issues.is_empty());
}

#[test]
fn stale_changes_fail_closed_and_leave_the_current_tree_in_place() {
    let (d, active) = fixture();
    let root = &active.root;
    let workspace = root.join(".musiclib/workspace.json");
    let original = fs::read(&workspace).unwrap();
    let result = edit_snapshot(
        root,
        active.summary.library_id,
        &[],
        |stage| {
            let mut ws = ensure_workspace(stage)?;
            ws.default_view = "builtin:albums".into();
            write_atomic_json(&stage.join(".musiclib/workspace.json"), &ws)?;
            fs::write(root.join(".musiclib/lyrics/added.lrc"), "[00:01.00]Test").unwrap();
            Ok(())
        },
        || Ok(()),
    );
    assert_eq!(result.unwrap_err(), BUSY);
    assert_eq!(fs::read(workspace).unwrap(), original);
    assert!(root.join(".musiclib/lyrics/added.lrc").exists());
    let copy = create(root, active.summary.library_id, d.path()).unwrap();
    assert!(copy.join(".musiclib/lyrics/added.lrc").is_file());
}

#[cfg(unix)]
#[test]
fn nested_symlinks_are_never_copied() {
    let (d, library) = fixture();
    std::os::unix::fs::symlink(d.path(), library.root.join(".musiclib/lyrics/link")).unwrap();
    assert!(create(&library.root, library.summary.library_id, d.path()).is_err());
}
