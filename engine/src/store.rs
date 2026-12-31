//! Keeps notes and settings as small JSON files on this computer.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

/// Deleted notes can be brought back for this long.
const KEEP_DELETED: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Far more than a note needs. Stops a runaway paste from filling the disk.
const MAX_NOTE_BYTES: usize = 5 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Note {
    pub id: String,
    /// When it last changed, in milliseconds since 1970.
    pub updated: u64,
    pub text: String,
    /// Corrections made in the text. Only the window reads these.
    #[serde(default)]
    pub fixes: Value,
    /// Words the person asked to keep as typed in this note.
    #[serde(default)]
    pub kept: Vec<String>,
}

pub struct Store {
    dir: PathBuf,
    /// Held while files change, so that two changes can't mix.
    changing: Mutex<()>,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self, String> {
        for d in ["notes", "deleted"] {
            fs::create_dir_all(dir.join(d)).map_err(|e| e.to_string())?;
        }
        let store = Self {
            dir: dir.into(),
            changing: Mutex::new(()),
        };
        store.forget_old(SystemTime::now());
        Ok(store)
    }

    fn hold(&self) -> MutexGuard<'_, ()> {
        self.changing.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn file(&self, folder: &str, id: &str) -> Result<PathBuf, String> {
        // The id becomes a file name, so allow nothing that could leave the folder.
        if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("bad note id".into());
        }
        // Windows treats these as devices, even with an extension.
        let low = id.to_ascii_lowercase();
        let port = low.strip_prefix("com").or(low.strip_prefix("lpt"));
        if ["con", "prn", "aux", "nul"].contains(&low.as_str())
            || port.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        {
            return Err("bad note id".into());
        }
        Ok(self.dir.join(folder).join(format!("{id}.json")))
    }

    /// Writes beside the file first, so a crash never leaves half a note.
    fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
        let part = path.with_extension("tmp");
        let mut f = fs::File::create(&part).map_err(|e| e.to_string())?;
        f.write_all(bytes)
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())?;
        drop(f);
        fs::rename(&part, path).map_err(|e| e.to_string())
    }

    /// All notes, newest first. A file that can't be read is left where it is.
    pub fn notes(&self) -> Result<Vec<Note>, String> {
        let mut out: Vec<Note> = Vec::new();
        for entry in fs::read_dir(self.dir.join("notes")).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_some_and(|x| x == "json") {
                let note = fs::read(&path)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Note>(&b).ok());
                // The name is what save and delete go by, so the two must match.
                out.extend(note.filter(|n| path.file_stem().is_some_and(|s| *s == *n.id)));
            }
        }
        out.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
        Ok(out)
    }

    pub fn save(&self, note: &Note) -> Result<(), String> {
        let path = self.file("notes", &note.id)?;
        let bytes = serde_json::to_vec(note).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_NOTE_BYTES {
            return Err("note too large".into());
        }
        let _held = self.hold();
        Self::write(&path, &bytes)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        let _held = self.hold();
        let from = self.file("notes", id)?;
        if !from.exists() {
            return Ok(()); // Never typed in, so never saved.
        }
        // Write it out again so that the 30 days count from now.
        let bytes = fs::read(&from).map_err(|e| e.to_string())?;
        Self::write(&self.file("deleted", id)?, &bytes)?;
        fs::remove_file(from).map_err(|e| e.to_string())
    }

    pub fn restore(&self, id: &str) -> Result<(), String> {
        let _held = self.hold();
        let from = self.file("deleted", id)?;
        let to = self.file("notes", id)?;
        if !from.exists() || to.exists() {
            return Ok(());
        }
        fs::rename(from, to).map_err(|e| e.to_string())
    }

    fn forget_old(&self, now: SystemTime) {
        let Ok(entries) = fs::read_dir(self.dir.join("deleted")) else {
            return;
        };
        for entry in entries.flatten() {
            let age = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok());
            if age.is_some_and(|a| a > KEEP_DELETED) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    pub fn settings(&self) -> Value {
        fs::read(self.dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Value::Null)
    }

    pub fn save_settings(&self, settings: &Value) -> Result<(), String> {
        let bytes = serde_json::to_vec(settings).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_NOTE_BYTES {
            return Err("settings too large".into());
        }
        let _held = self.hold();
        Self::write(&self.dir.join("settings.json"), &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, updated: u64) -> Note {
        Note {
            id: id.into(),
            updated,
            text: "Milk 🥛\nEggs".into(),
            fixes: serde_json::json!([]),
            kept: vec!["teh".into()],
        }
    }

    #[test]
    fn notes_survive_a_restart_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        store.save(&note("a1", 1)).unwrap();
        store.save(&note("b2", 2)).unwrap();
        let again = Store::open(dir.path()).unwrap();
        assert_eq!(again.notes().unwrap(), vec![note("b2", 2), note("a1", 1)]);
    }

    #[test]
    fn a_deleted_note_can_be_brought_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        store.save(&note("a1", 1)).unwrap();
        store.delete("a1").unwrap();
        assert!(store.notes().unwrap().is_empty());
        store.restore("a1").unwrap();
        assert_eq!(store.notes().unwrap(), vec![note("a1", 1)]);
        store.delete("neversaved").unwrap();
    }

    #[test]
    fn deleted_notes_go_for_good_after_30_days() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        store.save(&note("a1", 1)).unwrap();
        store.delete("a1").unwrap();
        store.forget_old(SystemTime::now() + Duration::from_secs(29 * 86400));
        assert!(dir.path().join("deleted/a1.json").exists());
        store.forget_old(SystemTime::now() + Duration::from_secs(31 * 86400));
        assert!(!dir.path().join("deleted/a1.json").exists());
    }

    #[test]
    fn ids_cannot_leave_the_notes_folder() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        for id in [
            "",
            "../settings",
            "a/b",
            "a\\b",
            "C:x",
            "nul.txt",
            "nul",
            "COM1",
            "a.b",
            "é",
        ] {
            assert!(store.save(&note(id, 1)).is_err(), "{id}");
            assert!(store.delete(id).is_err(), "{id}");
            assert!(store.restore(id).is_err(), "{id}");
        }
    }

    #[test]
    fn a_damaged_file_does_not_hide_the_other_notes() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        store.save(&note("a1", 1)).unwrap();
        fs::write(dir.path().join("notes/bad.json"), "{half").unwrap();
        fs::write(dir.path().join("settings.json"), "{half").unwrap();
        assert_eq!(store.notes().unwrap().len(), 1);
        assert_eq!(store.settings(), Value::Null);
        assert!(dir.path().join("notes/bad.json").exists());
    }
}
