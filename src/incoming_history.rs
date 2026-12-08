use crate::ui_cm_interface::Client;
use base::config::keys::OPTION_ALLOW_INCOMING_SESSION_HISTORY;
use hbb_common::{
    config::{self, Config, LocalConfig},
    log,
};
use serde_derive::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Mutex};

const MAX_ENTRIES: usize = 100;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    #[serde(default)]
    start: i64,
    // 0 while the session runs, or when the connection manager quit before it ended.
    #[serde(default)]
    end: i64,
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct History {
    #[serde(default)]
    entries: Vec<Entry>,
}

lazy_static::lazy_static! {
    // conn_id -> (start, peer id) of the rows this process opened. The lock also orders the
    // file writes, because `authorize` runs on the UI thread and the IPC tasks on another.
    static ref OPEN: Mutex<HashMap<i32, (i64, String)>> = Default::default();
}

fn path() -> std::path::PathBuf {
    Config::path("incoming_sessions.toml")
}

fn kind(client: &Client) -> &'static str {
    if client.is_file_transfer {
        "file"
    } else if client.is_view_camera {
        "camera"
    } else if client.is_terminal {
        "terminal"
    } else if !client.port_forward.is_empty() {
        "port-forward"
    } else {
        "remote"
    }
}

fn add(entries: &mut Vec<Entry>, entry: Entry) {
    entries.push(entry);
    if entries.len() > MAX_ENTRIES {
        let extra = entries.len() - MAX_ENTRIES;
        entries.drain(..extra);
    }
}

fn finish(entries: &mut [Entry], start: i64, id: &str, end: i64) -> bool {
    match entries
        .iter_mut()
        .rev()
        .find(|e| e.start == start && e.id == id && e.end == 0)
    {
        Some(entry) => {
            entry.end = end;
            true
        }
        None => false,
    }
}

fn store(entries: Vec<Entry>) {
    if let Err(err) = config::store_path(path(), History { entries }) {
        log::error!("Failed to store the incoming session history: {}", err);
    }
}

pub fn on_authorized(client: &Client) {
    if !client.authorized || !LocalConfig::get_bool_option(OPTION_ALLOW_INCOMING_SESSION_HISTORY) {
        return;
    }
    let mut open = OPEN.lock().unwrap();
    if open.contains_key(&client.id) {
        return;
    }
    let start = hbb_common::get_time();
    open.insert(client.id, (start, client.peer_id.clone()));
    let mut entries = config::load_path::<History>(path()).entries;
    add(
        &mut entries,
        Entry {
            start,
            end: 0,
            id: client.peer_id.clone(),
            name: client.name.clone(),
            kind: kind(client).to_owned(),
        },
    );
    store(entries);
}

pub fn on_removed(conn_id: i32) {
    let mut open = OPEN.lock().unwrap();
    let Some((start, id)) = open.remove(&conn_id) else {
        return;
    };
    let mut entries = config::load_path::<History>(path()).entries;
    if finish(&mut entries, start, &id, hbb_common::get_time()) {
        store(entries);
    }
}

#[cfg(feature = "flutter")]
pub fn get() -> String {
    let mut entries = config::load_path::<History>(path()).entries;
    entries.reverse();
    serde_json::to_string(&entries).unwrap_or_else(|_| "[]".to_owned())
}

#[cfg(feature = "flutter")]
pub fn clear() {
    if let Err(err) = std::fs::remove_file(path()) {
        if err.kind() != std::io::ErrorKind::NotFound {
            log::error!("Failed to clear the incoming session history: {}", err);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(start: i64, id: &str) -> Entry {
        Entry {
            start,
            id: id.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn keeps_only_the_newest_entries() {
        let mut entries = Vec::new();
        for start in 0..(MAX_ENTRIES as i64 + 5) {
            add(&mut entries, entry(start, "123"));
        }
        assert_eq!(entries.len(), MAX_ENTRIES);
        assert_eq!(entries[0].start, 5);
        assert_eq!(entries[MAX_ENTRIES - 1].start, MAX_ENTRIES as i64 + 4);
    }

    #[test]
    fn finish_sets_the_end_of_the_open_row_only() {
        let mut entries = vec![entry(1, "123"), entry(2, "123"), entry(2, "456")];
        assert!(finish(&mut entries, 2, "123", 9));
        assert_eq!(
            entries.iter().map(|e| e.end).collect::<Vec<_>>(),
            vec![0, 9, 0]
        );
        assert!(!finish(&mut entries, 2, "123", 10));
        assert!(!finish(&mut entries, 3, "123", 10));
    }
}
