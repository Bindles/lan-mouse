//! Shared desk messages for all PCs and the phone page.
//!
//! The daemon adds one line per note (sent or received) to a small local
//! feed. `lan-mouse messages` reads it, the Command Center shows it, and the
//! phone page shows it live.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::config::MessagesArgs;

const MAX_STORED: usize = 100;
const DEDUP_SECS: i64 = 2;

static WRITE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeskMessage {
    pub time: String,
    pub from: String,
    pub direction: String,
    pub text: String,
}

fn base_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir).join("lan-mouse");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".local").join("share").join("lan-mouse")
}

pub fn feed_path() -> PathBuf {
    base_dir().join("desk-messages.tsv")
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn clock(secs: i64) -> String {
    #[cfg(unix)]
    {
        let t = secs as libc::time_t;
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return utc_clock(secs);
        }
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    }
    #[cfg(not(unix))]
    {
        utc_clock(secs)
    }
}

fn utc_clock(secs: i64) -> String {
    let rem = secs.rem_euclid(86_400);
    format!("{:02}:{:02}", rem / 3600, (rem % 3600) / 60)
}

fn clean(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ").trim().to_string()
}

struct Entry {
    secs: i64,
    from: String,
    direction: String,
    text: String,
}

fn parse_line(line: &str) -> Option<Entry> {
    let mut parts = line.splitn(4, '\t');
    let secs = parts.next()?.parse().ok()?;
    let from = parts.next()?.to_string();
    let direction = parts.next()?.to_string();
    let text = parts.next()?.to_string();
    if text.is_empty() {
        return None;
    }
    Some(Entry {
        secs,
        from,
        direction,
        text,
    })
}

fn read_entries(path: &Path) -> Vec<Entry> {
    fs::read_to_string(path)
        .map(|s| s.lines().filter_map(parse_line).collect())
        .unwrap_or_default()
}

fn append_in(path: &Path, direction: &str, from: &str, text: &str, secs: i64) {
    let text = clean(text);
    if text.is_empty() {
        return;
    }
    let from = {
        let f = clean(from);
        if f.is_empty() { "You".to_string() } else { f }
    };
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = read_entries(path);
    if direction == "out" {
        if let Some(last) = entries.last() {
            if last.direction == "out"
                && last.text == text
                && secs.saturating_sub(last.secs) <= DEDUP_SECS
            {
                return;
            }
        }
    }
    entries.push(Entry {
        secs,
        from,
        direction: direction.to_string(),
        text,
    });
    if entries.len() > MAX_STORED {
        let cut = entries.len() - MAX_STORED;
        entries.drain(0..cut);
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut body = String::new();
    for e in &entries {
        body.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            e.secs, e.from, e.direction, e.text
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
        {
            let _ = file.write_all(body.as_bytes());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = fs::write(path, body);
    }
}

/// Add a message to the local desk feed. Direction is `in` or `out`.
pub fn append(direction: &str, from: &str, text: &str) {
    append_in(&feed_path(), direction, from, text, now_secs());
}

fn recent_in(path: &Path, limit: usize) -> Vec<DeskMessage> {
    let entries = read_entries(path);
    let start = entries.len().saturating_sub(limit);
    entries[start..]
        .iter()
        .map(|e| DeskMessage {
            time: clock(e.secs),
            from: e.from.clone(),
            direction: e.direction.clone(),
            text: e.text.clone(),
        })
        .collect()
}

/// Newest messages last, up to `limit`.
pub fn recent(limit: usize) -> Vec<DeskMessage> {
    recent_in(&feed_path(), limit)
}

pub fn run(args: MessagesArgs) -> Result<(), String> {
    let limit = args.limit.clamp(1, MAX_STORED);
    let messages = recent(limit);
    if args.json {
        println!(
            "{}",
            serde_json::to_string(&messages).map_err(|e| e.to_string())?
        );
    } else if messages.is_empty() {
        println!("No desk messages yet.");
    } else {
        for m in messages {
            let who = if m.direction == "out" {
                "You".to_string()
            } else {
                m.from
            };
            println!("{}  {}: {}", m.time, who, m.text);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_feed(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-desk-test-{}-{}-{}",
            tag,
            std::process::id(),
            now_secs()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir.join("messages.tsv")
    }

    #[test]
    fn append_keeps_order_and_cleans_text() {
        let path = temp_feed("order");
        append_in(
            &path,
            "in",
            "ASUS-TUF-Z790",
            "  hello\tthere\nfriend  ",
            100,
        );
        append_in(&path, "out", "linux-pc", "Lunch is ready", 101);
        let got = recent_in(&path, 10);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].from, "ASUS-TUF-Z790");
        assert_eq!(got[0].direction, "in");
        assert_eq!(got[0].text, "hello there friend");
        assert_eq!(got[1].from, "linux-pc");
        assert_eq!(got[1].text, "Lunch is ready");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn recent_respects_limit_and_serializes() {
        let path = temp_feed("limit");
        for i in 0..5 {
            append_in(&path, "in", "PC", &format!("msg {i}"), 200 + i);
        }
        let got = recent_in(&path, 2);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].text, "msg 3");
        assert_eq!(got[1].text, "msg 4");
        let json = serde_json::to_string(&got).unwrap();
        assert!(json.contains("\"direction\":\"in\""));
        assert!(json.contains("\"text\":\"msg 4\""));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn repeated_send_to_two_pcs_logs_once() {
        let path = temp_feed("dedup");
        append_in(&path, "out", "linux-pc", "same text", 300);
        append_in(&path, "out", "linux-pc", "same text", 301);
        assert_eq!(recent_in(&path, 10).len(), 1);
        append_in(&path, "out", "linux-pc", "same text", 305);
        assert_eq!(recent_in(&path, 10).len(), 2);
        append_in(&path, "in", "PC", "same text", 301);
        assert_eq!(recent_in(&path, 10).len(), 3);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn feed_caps_stored_messages() {
        let path = temp_feed("cap");
        for i in 0..(MAX_STORED + 7) {
            append_in(&path, "in", "PC", &format!("m{i}"), 400 + i as i64);
        }
        let got = recent_in(&path, MAX_STORED + 20);
        assert_eq!(got.len(), MAX_STORED);
        assert_eq!(got[0].text, "m7");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
