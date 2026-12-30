use super::*;
use crate::{
    app_state::ActiveLibrary,
    domain::{
        playlist::PlaylistDraft,
        query::{
            built_in_views, CustomField, Expr, QueryField, QueryOperator, QueryRequest, QuerySort,
            QueryValue, SortDirection,
        },
    },
    library::{scanner::scan_library, service::open_library},
    portable::{backup, playlists, views},
};
use std::{fs, process::Command};

fn setup() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir(&music).unwrap();
    let bytes = include_bytes!("../../../../fixtures/library-a/Café/four.wav");
    for name in ["test.wav", "second.wav", "unset.wav"] {
        fs::write(music.join(name), bytes).unwrap();
    }
    dir
}
fn open(dir: &Path, data: &str) -> ActiveLibrary {
    let lib = open_library(dir.join("music"), &dir.join(data), &dir.join("cache")).unwrap();
    scan_library(
        &lib.root,
        lib.summary.library_id,
        &lib.database,
        &lib.artwork_cache_dir,
        |_| {},
    )
    .unwrap();
    lib
}

const ID: Uuid = Uuid::from_u128(715);
fn write_credits(lib: &ActiveLibrary) -> Uuid {
    use crate::portable::credits::{self, CreditAction, TrackCredit};
    let id = lib
        .database
        .tracks_by_paths(&["test.wav".into()])
        .unwrap()
        .remove(0)
        .unwrap()
        .id;
    let action = CreditAction::Replace {
        items: vec![TrackCredit {
            name: "Ana".into(),
            role: "producer".into(),
            detail: "".into(),
            artist_id: Some(ID),
        }],
    };
    credits::apply(lib, id, "test.wav", None, action).unwrap();
    id
}

#[test]
fn credits_guard_stale_writes_restore_and_undo_after_reindex() {
    use crate::portable::credits::{self, CreditAction, TrackCredit};
    let dir = setup();
    let lib = open(dir.path(), "first");
    let before = fs::read(lib.root.join("test.wav")).unwrap();
    let id = write_credits(&lib);
    let sheet = credits::read(&lib, id).unwrap();
    assert_eq!(sheet.items[0].artist_id, Some(ID));
    let save = |expected: &str, revision: Option<Uuid>, items| {
        credits::apply(
            &lib,
            id,
            expected,
            revision,
            CreditAction::Replace { items },
        )
    };
    assert!(save("test.wav", None, vec![]).is_err());
    assert!(save("other.wav", sheet.revision, vec![]).is_err());
    let other = TrackCredit {
        name: " ANA ".into(),
        ..sheet.items[0].clone()
    };
    assert!(save("test.wav", sheet.revision, vec![other]).is_err());
    let dup = TrackCredit {
        name: "ANA".into(),
        ..sheet.items[0].clone()
    };
    assert!(save(
        "test.wav",
        sheet.revision,
        vec![sheet.items[0].clone(), dup]
    )
    .is_err());
    let mut new = sheet.items.clone();
    new[0].role = "composer".into();
    save("test.wav", sheet.revision, new.clone()).unwrap();
    let copy = backup::create(&lib.root, lib.summary.library_id, dir.path()).unwrap();
    let (source, review) =
        backup::selected_backup(&lib.root, lib.summary.library_id, &copy).unwrap();
    let file = lib.root.join(credits::FILE);
    let mut invalid: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    invalid["schema"] = serde_json::json!(2);
    let bytes = serde_json::to_vec(&invalid).unwrap();
    fs::write(&file, &bytes).unwrap();
    assert!(save("test.wav", sheet.revision, vec![]).is_err());
    assert!(backup::create(&lib.root, lib.summary.library_id, dir.path()).is_err());
    assert_eq!(fs::read(file).unwrap(), bytes);
    backup::restore_selected(&lib.root, &source, &review).unwrap();
    let rebuilt = open(dir.path(), "fresh");
    let id = rebuilt
        .database
        .tracks_by_paths(&["test.wav".into()])
        .unwrap()
        .remove(0)
        .unwrap()
        .id;
    let after = credits::read(&rebuilt, id).unwrap();
    assert_eq!(after.items, new);
    assert_eq!(after.undo.as_ref(), Some(&sheet.items));
    let reverted =
        credits::apply(&rebuilt, id, "test.wav", after.revision, CreditAction::Undo).unwrap();
    assert_eq!(reverted.items, sheet.items);
    assert_eq!(fs::read(lib.root.join("test.wav")).unwrap(), before);
}

fn write(lib: &ActiveLibrary) {
    let root = &lib.root;
    let mut fields = Fields::load(root).unwrap();
    fields.definitions.insert(
        ID,
        FieldDefinition {
            name: "Humor".into(),
            kind: FieldKind::List,
        },
    );
    for (path, first) in [("test.wav", "Vocal"), ("second.wav", "Ambiente")] {
        fields.tracks.insert(
            path.into(),
            BTreeMap::from([(ID, FieldValue::List(vec![first.into(), "Calmo".into()]))]),
        );
    }
    fields.save(root).unwrap();
    let field = QueryField::Custom(CustomField {
        kind: FieldKind::List,
        id: ID,
    });
    let mut view = built_in_views()
        .into_iter()
        .find(|v| v.id == "builtin:tracks")
        .unwrap();
    view.id = format!("view:{ID}");
    view.name = "Humor".into();
    view.pin_to_sidebar = false;
    view.layout.visible_fields.push(field);
    view.group_by = vec![field];
    view.sort = vec![QuerySort {
        field,
        direction: SortDirection::Asc,
    }];
    view.query = Expr::Predicate {
        field,
        op: QueryOperator::Eq,
        value: QueryValue::Text("calmo".into()),
    };
    let list = crate::domain::playlist::Playlist::from_draft(
        ID,
        PlaylistDraft::Smart {
            name: "Calmo".into(),
            query: view.query.clone(),
            sort: view.sort.clone(),
        },
    );
    views::save_view(root, view).unwrap();
    playlists::save_playlist(root, list).unwrap();
}
fn check(lib: &ActiveLibrary) {
    check_paths(lib, ["second.wav", "test.wav"]);
}
fn check_paths(lib: &ActiveLibrary, expected: [&str; 2]) {
    let root = &lib.root;
    let view = views::load_views(root)
        .unwrap()
        .into_iter()
        .find(|v| v.id == format!("view:{ID}"))
        .unwrap();
    assert_eq!(view.group_by[0], view.sort[0].field);
    assert!(view.layout.visible_fields.contains(&view.group_by[0]));
    let crate::domain::playlist::Playlist::Smart { query, sort, .. } =
        playlists::find_playlist(root, ID).unwrap()
    else {
        panic!()
    };
    assert_eq!(query, view.query);
    let req = QueryRequest {
        query,
        sort,
        entity: view.entity,
        page: 0,
        page_size: 10,
    };
    let ids = lib.database.playlist_ids(&req, 10).unwrap();
    assert_eq!(lib.database.playlist_paths(&req, 10).unwrap(), expected);
    let tracks = lib.database.tracks_by_ids(&ids).unwrap();
    assert_eq!(
        tracks
            .iter()
            .map(|t| t.rel_path.as_str())
            .collect::<Vec<_>>(),
        expected
    );
    let bad = QueryRequest {
        query: Expr::Not {
            item: Box::new(Expr::Predicate {
                field: QueryField::Custom(CustomField {
                    kind: FieldKind::Boolean,
                    id: ID,
                }),
                op: QueryOperator::Eq,
                value: QueryValue::Boolean(false),
            }),
        },
        ..req
    };
    assert!(lib.database.playlist_ids(&bad, 10).is_err());
    assert!(lib.database.playlist_paths(&bad, 10).is_err());
    assert!(lib.database.playlist_exceeds(&bad.query, 10).is_err());
    assert!(lib
        .database
        .execute_query(lib.summary.library_id, bad)
        .is_err());
}

#[test]
fn relink_preserves_cue_titles_and_smart_rules_through_restore() {
    use crate::domain::playlist::{StaticPlaylistItem, TrackHint};
    let d = setup();
    let lib = open(d.path(), "data");
    write(&lib);
    let track = lib
        .database
        .tracks_by_paths(&["test.wav".into()])
        .unwrap()
        .remove(0)
        .unwrap();
    let chapters = [(0, "Intro"), (200, "Finale"), (0, "Intro")];
    let list_id = Uuid::new_v4();
    let items = chapters
        .into_iter()
        .map(|(start, title)| StaticPlaylistItem {
            path: track.rel_path.clone(),
            cue_ms: Some(start),
            cue_end_ms: None,
            hint: TrackHint {
                title: Some(title.into()),
                ..TrackHint::from_track(&track)
            },
        })
        .collect();
    playlists::save_playlist(
        &lib.root,
        Playlist::from_draft(
            list_id,
            PlaylistDraft::Static {
                name: "Chapters".into(),
                items,
            },
        ),
    )
    .unwrap();
    fs::rename(lib.root.join("test.wav"), lib.root.join("moved.wav")).unwrap();
    let lib = open(d.path(), "data");
    let pair = |to: &str| relink::TrackMatch {
        from: "test.wav".into(),
        to: to.into(),
    };
    assert_eq!(
        relink::reconnect(&lib, vec![pair("second.wav")]).unwrap_err(),
        relink::CONFLICT
    );
    relink::reconnect(&lib, vec![pair("moved.wav")]).unwrap();
    let copy = backup::create(&lib.root, lib.summary.library_id, d.path()).unwrap();
    let (source, review) =
        backup::selected_backup(&lib.root, lib.summary.library_id, &copy).unwrap();
    fs::write(
        lib.root.join(format!(".musiclib/playlists/{list_id}.json")),
        b"{",
    )
    .unwrap();
    backup::restore_selected(&lib.root, &source, &review).unwrap();
    let rebuilt = open(d.path(), "fresh");
    check_paths(&rebuilt, ["second.wav", "moved.wav"]);
    let Playlist::Static { items, .. } = playlists::find_playlist(&rebuilt.root, list_id).unwrap()
    else {
        panic!()
    };
    assert_eq!(items.len(), chapters.len());
    for (item, (start, title)) in items.iter().zip(chapters) {
        assert_eq!(item.path, "moved.wav");
        assert_eq!(item.hint.title.as_deref(), Some(title));
        assert_eq!(item.cue_ms, Some(start));
        assert_eq!(item.cue_end_ms, (start == 0).then_some(200));
    }
}

#[test]
fn reconnect_refuses_target_history_even_before_it_reaches_the_index() {
    use crate::{domain::history::HistoryEvent, portable::events::append_event};
    let d = setup();
    let lib = open(d.path(), "data");
    write(&lib);
    fs::rename(lib.root.join("test.wav"), lib.root.join("moved.wav")).unwrap();
    let lib = open(d.path(), "data");
    let target = lib
        .database
        .tracks_by_paths(&["unset.wav".into()])
        .unwrap()
        .remove(0)
        .unwrap();
    append_event(
        &lib.root,
        ID,
        HistoryEvent::favorite(&target, true).unwrap(),
    )
    .unwrap();
    let before = fs::read(lib.root.join(FILE)).unwrap();
    let pair = relink::TrackMatch {
        from: "test.wav".into(),
        to: "unset.wav".into(),
    };
    assert_eq!(
        relink::reconnect(&lib, vec![pair]).unwrap_err(),
        relink::CONFLICT
    );
    assert_eq!(fs::read(lib.root.join(FILE)).unwrap(), before);
    assert!(!lib.root.join(".musiclib/relinks.json").exists());
}

#[test]
fn reconnect_preserves_notes_when_target_is_occupied_or_recording_differs() {
    use crate::lyrics::notes::{notes_at, ListeningNotes};
    for occupied in [true, false] {
        let d = setup();
        let lib = open(d.path(), "data");
        write(&lib);
        let path = if occupied { "unset.wav" } else { "test.wav" };
        let mut track = lib
            .database
            .tracks_by_paths(&[path.into()])
            .unwrap()
            .remove(0)
            .unwrap();
        if !occupied {
            track.duration_ms = Some(90000.);
        }
        let notes = ListeningNotes {
            edited: Some("[00:01]Original".into()),
            ..Default::default()
        };
        notes_at(&lib.root, &track, Some(notes)).unwrap();
        let note = fs::read_dir(lib.root.join(".musiclib/lyrics/listening"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let before = fs::read(&note).unwrap();
        fs::rename(lib.root.join("test.wav"), lib.root.join("moved.wav")).unwrap();
        let lib = open(d.path(), "data");
        let target = if occupied { "unset.wav" } else { "moved.wav" };
        let pair = relink::TrackMatch {
            from: "test.wav".into(),
            to: target.into(),
        };
        assert_eq!(
            relink::reconnect(&lib, vec![pair]).unwrap_err(),
            if occupied {
                relink::CONFLICT
            } else {
                "The saved lyrics belong to another recording."
            }
        );
        assert_eq!(fs::read(note).unwrap(), before);
        let fields = Fields::load(&lib.root).unwrap();
        assert!(fields.tracks.contains_key("test.wav"));
        assert!(!fields.tracks.contains_key(target));
        assert!(!lib.root.join(".musiclib/relinks.json").exists());
    }
}

#[test]
fn moved_again_and_reused_paths_are_reviewed_separately() {
    let d = setup();
    let lib = open(d.path(), "data");
    let root = &lib.root;
    fs::rename(root.join("test.wav"), root.join("first.wav")).unwrap();
    let lib = open(d.path(), "data");
    let pair = |from: &str, to: &str| relink::TrackMatch {
        from: from.into(),
        to: to.into(),
    };
    relink::reconnect(&lib, vec![pair("test.wav", "first.wav")]).unwrap();
    assert!(relink::review(&lib, None).unwrap().tracks.is_empty());
    fs::copy(root.join("second.wav"), root.join("test.wav")).unwrap();
    open(d.path(), "data");
    fs::rename(root.join("test.wav"), root.join("second-move.wav")).unwrap();
    let lib = open(d.path(), "data");
    let page = relink::review(&lib, None).unwrap();
    assert_eq!(page.tracks.len(), 1);
    assert_eq!(page.tracks[0].path, "test.wav");
    relink::reconnect(&lib, vec![pair("test.wav", "second-move.wav")]).unwrap();
    fs::rename(root.join("first.wav"), root.join("final.wav")).unwrap();
    // Only the confirmed portable mapping survives a clean rebuild.
    let fresh = open(d.path(), "fresh");
    let page = relink::review(&fresh, None).unwrap();
    assert_eq!(page.tracks.len(), 1);
    assert_eq!(page.tracks[0].path, "first.wav");
    relink::reconnect(&fresh, vec![pair("first.wav", "final.wav")]).unwrap();
    assert!(relink::review(&fresh, None).unwrap().tracks.is_empty());
}

#[test]
fn undo_only_reference_can_be_reconnected_after_losing_the_index() {
    let d = setup();
    let lib = open(d.path(), "data");
    write(&lib);
    let id = lib
        .database
        .tracks_by_paths(&["test.wav".into()])
        .unwrap()
        .remove(0)
        .unwrap()
        .id;
    let initial = read(&lib, &[id]).unwrap();
    let cleared = edit(
        &lib,
        &[id],
        initial.revision,
        FieldAction::Assign {
            id: ID,
            value: None,
        },
    )
    .unwrap();
    assert!(cleared.values[0].is_empty());
    fs::rename(lib.root.join("test.wav"), lib.root.join("moved.wav")).unwrap();
    let lib = open(d.path(), "fresh");
    let review = relink::review(&lib, None).unwrap();
    assert_eq!(review.tracks.len(), 1);
    assert_eq!(review.tracks[0].path, "test.wav");
    relink::reconnect(
        &lib,
        vec![relink::TrackMatch {
            from: "test.wav".into(),
            to: "moved.wav".into(),
        }],
    )
    .unwrap();
    let lib = open(d.path(), "reopened");
    let id = lib
        .database
        .tracks_by_paths(&["moved.wav".into()])
        .unwrap()
        .remove(0)
        .unwrap()
        .id;
    let sheet = read(&lib, &[id]).unwrap();
    let undone = edit(&lib, &[id], sheet.revision, FieldAction::Undo).unwrap();
    assert_eq!(undone.values, initial.values);
    check_paths(&lib, ["second.wav", "moved.wav"]);
}

#[test]
fn backup_rejects_orphaned_rules_and_allows_recovery_from_good_copy() {
    let d = setup();
    let lib = open(d.path(), "data");
    write(&lib);
    let snapshot = || backup::create(&lib.root, lib.summary.library_id, d.path());
    let copy = snapshot().unwrap();
    let mut fields = Fields::load(&lib.root).unwrap();
    fields.tracks.clear();
    fields.definitions.get_mut(&ID).unwrap().kind = FieldKind::Text;
    fields.save(&lib.root).unwrap();
    for absent in [false, true] {
        if absent {
            fs::rename(lib.root.join(FILE), d.path().join("detached.json")).unwrap();
        }
        let report = serde_json::to_value(backup::check(&lib).unwrap()).unwrap();
        assert_eq!(
            report["issues"],
            serde_json::json!([format!("playlists/{ID}.json"), format!("views/{ID}.json")])
        );
        assert!(snapshot().is_err());
    }
    let (source, review) =
        backup::selected_backup(&lib.root, lib.summary.library_id, &copy).unwrap();
    let previous = backup::restore_selected(&lib.root, &source, &review).unwrap();
    assert!(previous
        .join(format!(".musiclib/views/{ID}.json"))
        .is_file());
    assert!(!previous.join("backup.json").exists());
    check(&open(d.path(), "fresh"));
}

#[test]
fn overlapping_cover_previews_stay_scoped_to_their_library() {
    use crate::portable::overrides::{cover_bytes, persist_cover, stage_cover};
    let d = setup();
    let lib = open(d.path(), "data");
    let bytes = include_bytes!("../../../icons/128x128.png");
    let id = lib.summary.library_id;
    let cover = stage_cover(id, bytes).unwrap();
    assert!(persist_cover(&lib.root, Uuid::new_v4(), &cover.digest).is_err());
    stage_cover(Uuid::new_v4(), bytes).unwrap();
    persist_cover(&lib.root, id, &cover.digest).unwrap();
    assert!(cover_bytes(&lib.root, &cover.digest).is_ok());
}

#[test]
fn ordinary_edits_keep_ten_steps_after_reopening_and_never_rewrite_audio() {
    use crate::portable::overrides::{Catalog, EditedTrack};
    let d = setup();
    let lib = open(d.path(), "data");
    let original = fs::read(lib.root.join("test.wav")).unwrap();
    let save = |lib: &ActiveLibrary, title: Option<&str>| {
        let tracks = vec![lib
            .database
            .tracks_by_paths(&["test.wav".into()])
            .unwrap()
            .remove(0)
            .unwrap()];
        let mut catalog = Catalog::load(&lib.root).unwrap();
        let sheet = catalog.sheet(&lib.root, &tracks).unwrap();
        catalog.save(
            lib,
            &tracks,
            vec![EditedTrack {
                id: tracks[0].id,
                changes: BTreeMap::from([("title".into(), title.unwrap_or_default().into())]),
            }],
            sheet.revision,
            title.is_none(),
        )
    };
    for i in 0..12 {
        save(&lib, Some(&format!("Title {i}"))).unwrap();
    }
    let copy = backup::create(&lib.root, lib.summary.library_id, d.path()).unwrap();
    let reopened = open(d.path(), "rebuilt");
    for i in (1..11).rev() {
        save(&reopened, None).unwrap();
        assert_eq!(
            reopened.database.track_title("test.wav").unwrap(),
            Some(format!("Title {i}"))
        );
    }
    assert!(save(&reopened, None).is_err());
    let (source, review) =
        backup::selected_backup(&lib.root, lib.summary.library_id, &copy).unwrap();
    backup::restore_selected(&lib.root, &source, &review).unwrap();
    let restored = open(d.path(), "restored");
    save(&restored, None).unwrap();
    assert_eq!(
        restored
            .database
            .track_title("test.wav")
            .unwrap()
            .as_deref(),
        Some("Title 10")
    );
    let history = lib.root.join(".musiclib/overrides/tracks/history.json");
    let catalog = lib.root.join(".musiclib/overrides/tracks/catalog.json");
    let before = fs::read(&catalog).unwrap();
    fs::write(&history, br#"{"schema":99,"revisions":{}}"#).unwrap();
    assert!(save(&restored, Some("Not written")).is_err());
    assert_eq!(fs::read(catalog).unwrap(), before);
    assert_eq!(fs::read(lib.root.join("test.wav")).unwrap(), original);
}

#[test]
fn edit_batch_preview_dependencies_undo_and_columns() {
    let d = setup();
    let lib = open(d.path(), "device");
    write(&lib);
    lib.database.refresh_fields(&lib.root).unwrap();
    let ids = lib
        .database
        .tracks_by_paths(&["test.wav".into(), "second.wav".into()])
        .unwrap()
        .into_iter()
        .map(|t| t.unwrap().id)
        .collect::<Vec<_>>();
    let initial = read(&lib, &ids).unwrap();
    let info = &initial.fields[0];
    assert_eq!(info.views, ["Humor"]);
    assert_eq!(info.playlists, ["Calmo"]);
    assert_eq!(info.used, 2);
    assert!(edit(&lib, &ids, initial.revision, FieldAction::Remove { id: ID }).is_err());
    assert!(edit(
        &lib,
        &ids,
        initial.revision,
        FieldAction::Update {
            id: ID,
            definition: FieldDefinition {
                name: "Changed".into(),
                kind: FieldKind::Number
            }
        }
    )
    .is_err());
    let new = edit(
        &lib,
        &ids,
        initial.revision,
        FieldAction::Assign {
            id: ID,
            value: Some(FieldValue::List(vec!["Calmo".into()])),
        },
    )
    .unwrap();
    assert_eq!(new.values[0], new.values[1]);
    let renamed = edit(
        &lib,
        &ids,
        new.revision,
        FieldAction::Update {
            id: ID,
            definition: FieldDefinition {
                name: "Mood".into(),
                kind: FieldKind::List,
            },
        },
    )
    .unwrap();
    let reopened = open(d.path(), "other");
    let view = views::load_views(&reopened.root)
        .unwrap()
        .into_iter()
        .find(|v| v.id == format!("view:{ID}"))
        .unwrap();
    let page = reopened
        .database
        .execute_query(
            reopened.summary.library_id,
            QueryRequest {
                entity: view.entity,
                query: view.query,
                sort: view.sort,
                page: 0,
                page_size: 10,
            },
        )
        .unwrap();
    let crate::domain::query::QueryItems::Tracks(tracks) = page.items else {
        panic!()
    };
    assert_eq!(tracks.len(), 2);
    for t in tracks {
        assert_eq!(t.custom_fields.unwrap()[&ID.to_string()], ["Calmo"]);
    }
    let undo = edit(&reopened, &ids, renamed.revision, FieldAction::Undo).unwrap();
    assert_eq!(undo.fields[0].definition.name, "Humor");
    assert_eq!(
        edit(&reopened, &ids, undo.revision, FieldAction::Undo)
            .unwrap()
            .values,
        initial.values
    );
    check(&reopened);
}

#[test]
fn field_types_and_stale_revisions_are_checked_before_replace() {
    assert!(valid_date("2024-02-29"));
    for date in ["2023-02-29", "2026-04-31", "2026-1-02", "0000-01-01", "🗓️"] {
        assert!(!valid_date(date));
    }
    assert!(!FieldKind::List.accepts(&FieldValue::List(vec!["Ok".into(), "ok".into()])));
    let dir = setup();
    let lib = open(dir.path(), "data");
    let mut fields = Fields::load(&lib.root).unwrap();
    let mut stale = Fields::load(&lib.root).unwrap();
    for (kind, val) in [
        (FieldKind::Boolean, FieldValue::Boolean(false)),
        (FieldKind::Number, FieldValue::Number(0.)),
        (FieldKind::Date, FieldValue::Text("2024-02-29".into())),
        (FieldKind::Text, FieldValue::Text("Test".into())),
    ] {
        let id = Uuid::new_v4();
        fields.definitions.insert(
            id,
            FieldDefinition {
                name: kind.key().into(),
                kind,
            },
        );
        fields
            .tracks
            .entry("test.wav".into())
            .or_default()
            .insert(id, val);
    }
    fields.save(&lib.root).unwrap();
    assert!(stale.save(&lib.root).is_err());
    assert_eq!(Fields::load(&lib.root).unwrap().tracks, fields.tracks);
    let path = lib.root.join(FILE);
    let mut future = serde_json::to_value(&fields).unwrap();
    future["schema"] = 9.into();
    let bytes = serde_json::to_vec(&future).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert!(fields.save(&lib.root).is_err());
    assert!(backup::create(&lib.root, lib.summary.library_id, dir.path()).is_err());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn fields_rules_and_renamed_labels_survive_restore_and_index_rebuild() {
    let dir = setup();
    let lib = open(dir.path(), "data");
    write(&lib);
    let mut fields = Fields::load(&lib.root).unwrap();
    fields.definitions.get_mut(&ID).unwrap().name = "Mood".into();
    fields.save(&lib.root).unwrap();
    let copy = backup::create(&lib.root, lib.summary.library_id, dir.path()).unwrap();
    let (source, review) =
        backup::selected_backup(&lib.root, lib.summary.library_id, &copy).unwrap();
    fs::write(lib.root.join(FILE), b"{").unwrap();
    let saved = backup::restore_selected(&lib.root, &source, &review).unwrap();
    assert_eq!(fs::read(saved.join(FILE)).unwrap(), b"{");
    for data in ["data", "fresh"] {
        let rebuilt = open(dir.path(), data);
        assert_eq!(
            Fields::load(&rebuilt.root).unwrap().definitions[&ID].name,
            "Mood"
        );
        check(&rebuilt);
    }
}

#[test]
#[ignore = "run export and verify in separate processes with BASIS_FIELD_FIXTURE"]
fn field_library_between_systems() {
    let dir = std::path::PathBuf::from(std::env::var_os("BASIS_FIELD_FIXTURE").unwrap());
    let music = dir.join("music");
    let bytes = include_bytes!("../../../../fixtures/library-a/Café/four.wav");
    let names = ["test.wav", "second.wav", "unset.wav"];
    let marker = dir.join("disposable-field-library");
    match std::env::var("BASIS_FIELD_STEP").unwrap().as_str() {
        "export" => {
            // Never create test files in an existing directory.
            fs::create_dir(&dir).unwrap();
            fs::create_dir(&music).unwrap();
            for name in names {
                fs::write(music.join(name), bytes).unwrap();
            }
            let lib = open(&dir, "writer");
            write(&lib);
            let mut fields = Fields::load(&lib.root).unwrap();
            fields.definitions.get_mut(&ID).unwrap().name = "Sensação".into();
            fields.save(&lib.root).unwrap();
            fs::write(marker, lib.summary.library_id.to_string()).unwrap();
        }
        "verify" => {
            let original = fs::read_to_string(marker).unwrap().parse::<Uuid>().unwrap();
            for name in names {
                assert_eq!(fs::read(music.join(name)).unwrap(), bytes);
            }
            assert!(!dir.join("writer").exists());
            for index in ["reader", "rebuilt"] {
                assert!(!dir.join(index).exists());
                let lib = open(&dir, index);
                assert_eq!(lib.summary.library_id, original);
                assert_eq!(
                    Fields::load(&lib.root).unwrap().definitions[&ID].name,
                    "Sensação"
                );
                check(&lib);
            }
        }
        _ => panic!("expected export or verify"),
    }
    for name in names {
        assert_eq!(fs::read(music.join(name)).unwrap(), bytes);
    }
}

#[test]
#[ignore = "requires the isolated v0.16.1 test binary built with scripts/compat-0.16.1.rs"]
fn shared_library_both_write_orders() {
    let program = std::env::var_os("BASIS_LEGACY_PROBE").unwrap();
    for old_first in [true, false] {
        let d = setup();
        let dir = d.path();
        fs::write(dir.join("disposable-compat-fixture"), b"").unwrap();
        let legacy = || {
            assert!(Command::new(&program)
                .args(["--ignored", "--exact", "compat_probe::edit_standard_tags"])
                .env("BASIS_COMPAT_TEST_DIR", dir)
                .status()
                .unwrap()
                .success())
        };
        if old_first {
            legacy();
        }
        let lib = open(dir, "data");
        write(&lib);
        write_credits(&lib);
        let snapshot = || {
            [
                FILE.to_owned(),
                crate::portable::credits::FILE.to_owned(),
                format!(".musiclib/views/{ID}.json"),
                format!(".musiclib/playlists/{ID}.json"),
            ]
            .map(|f| fs::read(lib.root.join(f)).unwrap())
        };
        let expected = snapshot();
        if !old_first {
            legacy();
        }
        assert_eq!(snapshot(), expected);
        for data in ["data", "fresh"] {
            let reopened = open(dir, data);
            assert_eq!(
                reopened
                    .database
                    .track_title("test.wav")
                    .unwrap()
                    .as_deref(),
                Some("Legacy edit")
            );
            check(&reopened);
        }
    }
}
