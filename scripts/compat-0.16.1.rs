// Test-only module compiled inside an isolated archive of v0.16.1.
// The current test harness supplies a private disposable library.
use crate::{
    domain::{
        playlist::{Playlist, PlaylistDraft},
        query::built_in_views,
    },
    library::{scanner::scan_library, service::open_library},
    portable::{
        overrides::{Catalog, EditedTrack},
        playlists, views,
    },
};
use std::{fs, path::PathBuf};
use uuid::Uuid;

#[test]
#[ignore]
fn edit_standard_tags() {
    let dir = PathBuf::from(std::env::var_os("BASIS_COMPAT_TEST_DIR").unwrap());
    assert!(dir.join("disposable-compat-fixture").is_file());
    let root = dir.join("music");
    let lib = open_library(root.clone(), &dir.join("data"), &dir.join("cache")).unwrap();
    scan_library(
        &root,
        lib.summary.library_id,
        &lib.database,
        &lib.artwork_cache_dir,
        |_| {},
    )
    .unwrap();
    let track = lib
        .database
        .tracks_by_paths(&["test.wav".into()])
        .unwrap()
        .remove(0)
        .unwrap();
    let mut catalog = Catalog::load(&root).unwrap();
    let sheet = catalog.sheet(&root, std::slice::from_ref(&track)).unwrap();
    let mut changes = sheet.tracks[0].changes.clone();
    changes.insert("title".into(), "Legacy edit".into());
    catalog
        .save(
            &lib,
            std::slice::from_ref(&track),
            vec![EditedTrack {
                id: track.id,
                changes,
            }],
            sheet.revision,
            false,
        )
        .unwrap();
    if root.join(".musiclib/fields.json").exists() {
        let id = Uuid::from_u128(715);
        let mut replacement = built_in_views().remove(0);
        replacement.id = format!("view:{id}");
        let nav = views::load_navigation(&root).unwrap();
        assert!(!nav.warnings.is_empty());
        assert!(nav.views.iter().all(|v| v.id != replacement.id));
        assert!(views::delete_view(&root, &replacement.id).is_err());
        assert!(views::save_view(&root, replacement).is_err());
        let lists = playlists::load_playlists(&root).unwrap();
        assert!(!lists.warnings.is_empty());
        assert!(lists.playlists.is_empty());
        assert!(playlists::delete_playlist(&root, id).is_err());
        let list = Playlist::from_draft(
            id,
            PlaylistDraft::Static {
                name: "Legacy".into(),
                items: vec![],
            },
        );
        assert!(playlists::save_playlist(&root, list).is_err());
        assert!(
            fs::metadata(root.join(".musiclib/fields.json"))
                .unwrap()
                .len()
                > 0
        );
    }
}
