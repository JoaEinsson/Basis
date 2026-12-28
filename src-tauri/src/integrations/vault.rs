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
fn access(service: Service, op: Operation<'_>) -> Result<String, String> {
    let entry =
        keyring::Entry::new("Basis Audio Player", name(service)).map_err(|_| UNAVAILABLE)?;
    match op {
        Operation::Save(data) => entry.set_password(data).map(|_| String::new()),
        Operation::Read => entry.get_password(),
        Operation::Remove => match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(String::new()),
            other => other.map(|_| String::new()),
        },
    }
    .map_err(|_| UNAVAILABLE.into())
}
#[cfg(target_os = "linux")]
fn access(service: Service, op: Operation<'_>) -> Result<String, String> {
    use dbus_secret_service::{EncryptionType, SecretService};
    let ss = SecretService::connect(EncryptionType::Dh).map_err(|_| UNAVAILABLE)?;
    let collection = ss.get_default_collection().map_err(|_| UNAVAILABLE)?;
    if collection.is_locked().map_err(|_| UNAVAILABLE)? {
        return Err(UNAVAILABLE.into());
    }
    let attrs = std::collections::HashMap::from([
        ("application", "Basis Audio Player"),
        ("service", name(service)),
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
    if items.len() != 1 {
        return Err(UNAVAILABLE.into());
    }
    String::from_utf8(items[0].get_secret().map_err(|_| UNAVAILABLE)?)
        .map_err(|_| UNAVAILABLE.into())
}
pub(super) fn save(service: Service, account: &Account) -> Result<(), String> {
    let data = serde_json::to_string(account).map_err(|_| UNAVAILABLE)?;
    access(service, Operation::Save(&data))?;
    Ok(())
}
pub(super) fn read(service: Service) -> Result<Account, String> {
    serde_json::from_str(&access(service, Operation::Read)?).map_err(|_| UNAVAILABLE.into())
}
pub(super) fn remove(service: Service) -> Result<(), String> {
    access(service, Operation::Remove)?;
    Ok(())
}
