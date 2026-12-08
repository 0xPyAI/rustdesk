use crate::ui_cm_interface::Client;
use base::config::keys::OPTION_ENABLE_INCOMING_SESSION_HISTORY;
#[cfg(feature = "flutter")]
use hbb_common::config::PeerConfig;
use hbb_common::{
    config::{self, Config, LocalConfig},
    log,
};
use serde_derive::{Deserialize, Serialize};
use std::sync::Mutex;

const MAX_PEERS: usize = 100;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    // When the latest session of this peer was authorized, in ms since the Unix epoch.
    #[serde(default)]
    time: i64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct History {
    // Newest first, one entry per peer.
    #[serde(default)]
    entries: Vec<Entry>,
}

lazy_static::lazy_static! {
    // `authorize` runs on the UI thread and the IPC tasks on another, so the
    // read-modify-write of the file must not interleave.
    static ref LOCK: Mutex<()> = Default::default();
}

fn path() -> std::path::PathBuf {
    Config::path("incoming_sessions.toml")
}

fn add(entries: &mut Vec<Entry>, entry: Entry) {
    entries.retain(|e| e.id != entry.id);
    entries.insert(0, entry);
    entries.truncate(MAX_PEERS);
}

fn store(history: History) {
    if let Err(err) = config::store_path(path(), history) {
        log::error!("Failed to store the incoming sessions: {}", err);
    }
}

pub fn on_authorized(client: &Client) {
    if !client.authorized || !LocalConfig::get_bool_option(OPTION_ENABLE_INCOMING_SESSION_HISTORY) {
        return;
    }
    let _lock = LOCK.lock().unwrap();
    let mut history = config::load_path::<History>(path());
    add(
        &mut history.entries,
        Entry {
            id: client.peer_id.clone(),
            name: client.name.clone(),
            time: hbb_common::get_time(),
        },
    );
    store(history);
}

#[cfg(feature = "flutter")]
pub fn remove(id: &str) {
    let _lock = LOCK.lock().unwrap();
    let mut history = config::load_path::<History>(path());
    let len = history.entries.len();
    history.entries.retain(|e| e.id != id);
    if history.entries.len() != len {
        store(history);
    }
}

// Adds the peers that connected to this device to the JSON list of recent peers.
#[cfg(feature = "flutter")]
pub fn add_to_recent_peers(peers: String) -> String {
    if !LocalConfig::get_bool_option(OPTION_ENABLE_INCOMING_SESSION_HISTORY) {
        return peers;
    }
    let entries = config::load_path::<History>(path()).entries;
    if entries.is_empty() {
        return peers;
    }
    let recent = if peers.is_empty() {
        Vec::new()
    } else {
        let Ok(recent) = serde_json::from_str(&peers) else {
            return peers;
        };
        recent
    };
    let times = PeerConfig::get_vec_id_modified_time_path(&None)
        .into_iter()
        .map(|(id, time, _)| {
            let time = time
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            (id, time)
        })
        .collect();
    serde_json::to_string(&merge(recent, &times, entries)).unwrap_or(peers)
}

// `times` holds the last outgoing session of each recent peer. The result is newest first.
#[cfg(any(feature = "flutter", test))]
fn merge(
    recent: Vec<serde_json::Map<String, serde_json::Value>>,
    times: &std::collections::HashMap<String, i64>,
    entries: Vec<Entry>,
) -> Vec<serde_json::Map<String, serde_json::Value>> {
    let mut peers: Vec<_> = recent
        .into_iter()
        .map(|peer| {
            let time = peer
                .get("id")
                .and_then(|id| id.as_str())
                .and_then(|id| times.get(id))
                .copied()
                .unwrap_or(0);
            (time, peer)
        })
        .collect();
    for entry in entries {
        let incoming = serde_json::Value::String(entry.time.to_string());
        match peers
            .iter_mut()
            .find(|(_, peer)| peer.get("id").and_then(|id| id.as_str()) == Some(entry.id.as_str()))
        {
            Some((time, peer)) => {
                *time = (*time).max(entry.time);
                peer.insert("incoming".to_owned(), incoming);
            }
            None => {
                let mut peer = serde_json::Map::new();
                peer.insert("id".to_owned(), serde_json::Value::String(entry.id));
                peer.insert("username".to_owned(), serde_json::Value::String(entry.name));
                peer.insert("incoming".to_owned(), incoming);
                peers.push((entry.time, peer));
            }
        }
    }
    peers.sort_by(|a, b| b.0.cmp(&a.0));
    peers.into_iter().map(|(_, peer)| peer).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, time: i64) -> Entry {
        Entry {
            id: id.to_owned(),
            name: format!("name {id}"),
            time,
        }
    }

    #[test]
    fn keeps_one_entry_per_peer_newest_first() {
        let mut entries = Vec::new();
        add(&mut entries, entry("1", 1));
        add(&mut entries, entry("2", 2));
        add(&mut entries, entry("1", 3));
        assert_eq!(entries, vec![entry("1", 3), entry("2", 2)]);
        for time in 4..(MAX_PEERS as i64 + 10) {
            add(&mut entries, entry(&time.to_string(), time));
        }
        assert_eq!(entries.len(), MAX_PEERS);
        assert_eq!(entries[0].time, MAX_PEERS as i64 + 9);
    }

    #[test]
    fn merges_incoming_peers_into_recent_peers_by_time() {
        let recent = serde_json::from_str(r#"[{"id":"a","alias":"A"},{"id":"b"}]"#).unwrap();
        let times = [("a".to_owned(), 50), ("b".to_owned(), 10)].into();
        let merged = merge(recent, &times, vec![entry("c", 30), entry("b", 60)]);
        assert_eq!(
            serde_json::to_value(merged).unwrap(),
            serde_json::json!([
                {"id": "b", "incoming": "60"},
                {"id": "a", "alias": "A"},
                {"id": "c", "username": "name c", "incoming": "30"},
            ])
        );
    }
}
