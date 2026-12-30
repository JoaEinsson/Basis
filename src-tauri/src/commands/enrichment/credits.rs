use super::*;
use crate::portable::credits::TrackCredit;
use std::collections::BTreeSet;

fn links(data: &Value, recording: Uuid) -> Result<Vec<TrackCredit>, String> {
    if id(data) != Some(recording.to_string()) || !data["relations"].is_array() {
        return Err("Invalid MusicBrainz response".into());
    }
    let mut seen = BTreeSet::new();
    let mut items = vec![];
    let mut add = |artist: &Value, credit: &str, role: &str, detail: String| {
        let Some(artist_id) = id(artist).and_then(|s| Uuid::parse_str(&s).ok()) else {
            return;
        };
        let name = if credit.is_empty() {
            text(&artist["name"])
        } else {
            credit
        };
        let item = TrackCredit {
            name: name.to_owned(),
            artist_id: Some(artist_id),
            role: role.to_owned(),
            detail,
        };
        if item.valid() && seen.insert(item.identity()) {
            items.push(item)
        }
    };
    for credit in array(&data["artist-credit"]) {
        add(
            &credit["artist"],
            text(&credit["name"]),
            "artist",
            String::new(),
        );
    }
    let relations = array(&data["relations"]);
    let works = relations
        .iter()
        .filter(|r| r["type"] == "performance" && r["target-type"] == "work")
        .flat_map(|r| array(&r["work"]["relations"]));
    for r in relations.iter().chain(works) {
        if r["target-type"] != "artist" {
            continue;
        }
        let detail = array(&r["attributes"])
            .iter()
            .map(text)
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        add(
            &r["artist"],
            text(&r["target-credit"]),
            text(&r["type"]),
            detail,
        );
    }
    if items.len() > 128 {
        return Err("Too many credits.".into());
    }
    Ok(items)
}
fn recording_url(recording: Uuid) -> String {
    format!("https://musicbrainz.org/ws/2/recording/{recording}?inc=artist-credits+artist-rels+work-rels+work-level-rels&fmt=json")
}

#[tauri::command]
#[specta::specta]
pub async fn metadata_credits(app: AppHandle, recording: Uuid) -> Result<Vec<TrackCredit>, String> {
    albums::requested(app, recording_url(recording), false, move |v| {
        links(v, recording)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    #[ignore = "contacts MusicBrainz using a public recording ID"]
    fn public_recording_credits() {
        let dir = tempfile::tempdir().unwrap();
        let recording = Uuid::parse_str("b5d7d380-f43a-4c1f-a5de-694150b093ac").unwrap();
        let (list, _) = cached_response(dir.path(), &recording_url(recording), false, false, |v| {
            links(v, recording)
        })
        .unwrap();
        assert!(!list.is_empty());
        println!("{} credits", list.len());
    }
    #[test]
    fn preserves_instruments_and_composer_roles_without_double_counting() {
        let recording = Uuid::new_v4();
        let artist = json!({"name":"Artist","id":Uuid::new_v4()});
        let compose = json!({"artist":artist,"type":"composer","target-type":"artist"});
        let other = json!({"artist":artist,"type":"producer","target-type":"artist","target-credit":"A. Other"});
        let data = json!({"id":recording,"artist-credit":[{"artist":artist}],"relations":[
            {"artist":artist,"type":"instrument","attributes":["violin"],"target-type":"artist"},
            {"type":"performance","target-type":"work","work":{"relations":[compose,compose]}},
            {"type":"instrument","target-type":"artist","artist":{"name":"Unknown"}},
            other,other
        ]});
        let items = links(&data, recording).unwrap();
        assert_eq!(items.len(), 4);
        assert_eq!(items[1].detail, "violin");
        assert_eq!(items[2].name, "A. Other");
        assert_eq!(items[3].role, "composer");
        assert!(links(&data, Uuid::new_v4()).is_err());
    }
}
