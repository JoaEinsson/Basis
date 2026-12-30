use super::Service;
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
pub(super) struct Account {
    pub key: String,
    pub secret: String,
    pub session: String,
    pub name: String,
}
const UNAVAILABLE: &str = "Unlock the system credential store and try again";
fn name(s: Service) -> &'static str {
    match s {
        Service::LastFm => "lastfm",
        Service::ListenBrainz => "listenbrainz",
        Service::Discord => "discord",
    }
}
enum Operation<'a> {
    Read,
    Save(&'a str),
    Remove,
}
#[cfg(windows)]
fn access(service: &str, op: Operation<'_>) -> Result<String, String> {
    let entry = keyring::Entry::new("Basis Audio Player", service).map_err(|_| UNAVAILABLE)?;
    match op {
        Operation::Save(data) => entry.set_password(data).map(|_| String::new()),
        Operation::Read => match entry.get_password() {
            Err(keyring::Error::NoEntry) => Ok(String::new()),
            result => result,
        },
        Operation::Remove => match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(String::new()),
            other => other.map(|_| String::new()),
        },
    }
    .map_err(|_| UNAVAILABLE.into())
}
#[cfg(target_os = "linux")]
fn access(service: &str, op: Operation<'_>) -> Result<String, String> {
    use dbus_secret_service::{EncryptionType, SecretService};
    let ss = SecretService::connect(EncryptionType::Dh).map_err(|_| UNAVAILABLE)?;
    let collection = ss.get_default_collection().map_err(|_| UNAVAILABLE)?;
    if collection.is_locked().map_err(|_| UNAVAILABLE)? {
        return Err(UNAVAILABLE.into());
    }
    let attrs = std::collections::HashMap::from([
        ("application", "Basis Audio Player"),
        ("service", service),
    ]);
    if let Operation::Save(data) = op {
        collection
            .create_item(
                "Basis Audio Player",
                attrs,
                data.as_bytes(),
                true,
                "application/json",
            )
            .map_err(|_| UNAVAILABLE)?;
        return Ok(String::new());
    }
    let items = collection.search_items(attrs).map_err(|_| UNAVAILABLE)?;
    if matches!(op, Operation::Remove) {
        for item in items {
            item.delete().map_err(|_| UNAVAILABLE)?;
        }
        return Ok(String::new());
    }
    if items.is_empty() {
        return Ok(String::new());
    }
    if items.len() != 1 {
        return Err(UNAVAILABLE.into());
    }
    String::from_utf8(items[0].get_secret().map_err(|_| UNAVAILABLE)?)
        .map_err(|_| UNAVAILABLE.into())
}
pub(super) fn save(service: Service, account: &Account) -> Result<(), String> {
    let data = serde_json::to_string(account).map_err(|_| UNAVAILABLE)?;
    access(name(service), Operation::Save(&data))?;
    Ok(())
}
pub(super) fn read(service: Service) -> Result<Account, String> {
    serde_json::from_str(&access(name(service), Operation::Read)?).map_err(|_| UNAVAILABLE.into())
}
pub(super) fn remove(service: Service) -> Result<(), String> {
    access(name(service), Operation::Remove)?;
    Ok(())
}

#[derive(Serialize, Deserialize)]
pub(crate) struct AcoustKeys {
    pub client: String,
    pub user: String,
}

pub(crate) fn acoust_keys() -> Result<Option<AcoustKeys>, String> {
    let stored = access("acoustid", Operation::Read)?;
    if stored.is_empty() {
        return Ok(None);
    }
    serde_json::from_str(&stored)
        .map(Some)
        .map_err(|_| UNAVAILABLE.into())
}

pub(crate) fn update_acoust_keys(keys: Option<AcoustKeys>) -> Result<(), String> {
    if let Some(keys) = keys {
        let data = serde_json::to_string(&keys).map_err(|_| UNAVAILABLE)?;
        access("acoustid", Operation::Save(&data))?;
    } else {
        access("acoustid", Operation::Remove)?;
    }
    Ok(())
}
