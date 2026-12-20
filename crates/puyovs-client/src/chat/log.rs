//! Chat logs, in Legacy's layout: one folder per chatroom under
//! `User/Logs/`, one file per day named `yyyy-M-d.html` (no zero padding),
//! holding plain text lines `[hh:mm] nick: message` (`ChatroomForm`'s
//! destructor and `appendLine`). Private messages go in the log of the
//! chatroom they went through, as Legacy shows them there: `<nick>: message`
//! received, `me >> nick: message` sent.
//!
//! Legacy writes the whole session when the chatroom closes; this client
//! appends each line as it comes, so a crash loses nothing.

use super::{Chat, LogLine};
use crate::data::DataFolder;
use crate::i18n::Strings;
use crate::settings::Settings;
use bevy::prelude::*;
use std::io::Write;
use std::path::PathBuf;

/// The logs folder inside `User/`.
pub const LOGS_DIR: &str = "Logs";

impl LogLine {
    /// The line as Legacy writes it, without the time.
    pub fn text(&self, strings: &Strings) -> String {
        match self {
            LogLine::Said { from, text } => format!("{from}: {text}"),
            LogLine::PrivateIn { from, text } => format!("<{from}>: {text}"),
            LogLine::PrivateOut { me, to, text } => format!("{me} >> {to}: {text}"),
            LogLine::Notice(tr) => tr.resolve(strings),
        }
    }
}

/// A chatroom's log folder. Characters no file system takes are replaced,
/// so a chatroom name can't leave `Logs/`.
pub fn room_dir(folder: &DataFolder, room: &str) -> PathBuf {
    let mut name: String = room
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    if name.trim_matches('.').is_empty() {
        name = "_".repeat(name.len().max(1));
    }
    folder.user_dir().join(LOGS_DIR).join(name)
}

/// Appends the waiting lines to their logs, when "save chat logs" is on.
pub fn write_logs(
    mut chat: ResMut<Chat>,
    settings: Res<Settings>,
    folder: Res<DataFolder>,
    strings: Res<Strings>,
) {
    if chat.to_log.is_empty() {
        return;
    }
    let lines = std::mem::take(&mut chat.to_log);
    if !settings.save_chat_logs {
        return;
    }
    let now = chrono::Local::now();
    let file_name = format!("{}.html", now.format("%Y-%-m-%-d"));
    let time = now.format("%H:%M");
    for (room, line) in lines {
        let dir = room_dir(&folder, &room);
        let path = dir.join(&file_name);
        let result = std::fs::create_dir_all(&dir).and_then(|()| {
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)?;
            writeln!(file, "[{time}] {}", line.text(&strings))
        });
        if let Err(e) = result {
            warn!("cannot write {}: {e}", path.display());
        }
    }
}
