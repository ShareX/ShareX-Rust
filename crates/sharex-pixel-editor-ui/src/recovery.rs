//! `UI/Recovery.cs`: copies of sprites with unsaved changes, kept so they can be restored after a crash. Each editor
//! window writes into its own session folder under `PixelEditorRecovery` beside the settings file, which holds a lock
//! file while the window is open ([`crate::sys::hold_lock`]); a session folder whose lock isn't held belongs to an editor
//! that ended without cleaning up. The copies are projects (`.sxpixel`) with a JSON note beside each (the original
//! path, the title and when it was written), in the formats C# writes, so either editor can restore the other's.

use std::collections::HashMap;
use std::fs::File;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveDateTime};
use sharex_pixel_editor::sprite::SpriteState;
use sharex_pixel_editor::{Sprite, project};

const LOCK_NAME: &str = "session.lock";
const PROJECT_SUFFIX: &str = ".sxpixel";
const INFO_SUFFIX: &str = ".json";

/// A sprite left behind by an editor that did not close normally (`RecoveredSprite`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecoveredSprite {
    pub project_path: PathBuf,
    pub original_path: Option<String>,
    pub title: String,
    pub saved_at: NaiveDateTime,
}

/// The note beside a copy (`Recovery.Info`), as Newtonsoft writes it: `OriginalPath`, `Title`, `SavedAt`.
#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Info {
    original_path: Option<String>,
    title: String,
    saved_at: Option<String>,
}

/// One sprite's copy: its file name, and the history state it holds (`None` after a failed write, so the next backup
/// writes it again).
struct Entry {
    name: String,
    state: Option<Arc<SpriteState>>,
}

/// One copy to write: where, what, and the note.
struct Job {
    name: String,
    state: Arc<SpriteState>,
    title: String,
    file_path: Option<PathBuf>,
    info: String,
}

pub(crate) struct Recovery {
    root: PathBuf,
    /// By view id (C# keys them by the sprite object, which a view holds for its life).
    entries: HashMap<u64, Entry>,
    session: Option<PathBuf>,
    lock: Option<File>,
    next: u32,
    /// The copies being written: the thread (giving the names of those that failed) and the names it writes.
    writing: Option<(JoinHandle<Vec<String>>, Vec<String>)>,
    /// Copies removed while they were being written, deleted once the writing ends (the thread would make them again).
    removed: Vec<String>,
    /// How long a session folder without a lock yet counts as just made (30 seconds).
    fresh: Duration,
}

/// `SavedAt` as Newtonsoft writes a local `DateTime`: ISO 8601 with up to seven fraction digits (trailing zeros
/// dropped) and the offset.
fn json_date(at: DateTime<Local>) -> String {
    let fraction = format!("{:07}", at.timestamp_subsec_nanos() / 100);
    let fraction = fraction.trim_end_matches('0');
    let fraction = if fraction.is_empty() { String::new() } else { format!(".{fraction}") };
    format!("{}{fraction}{}", at.format("%Y-%m-%dT%H:%M:%S"), at.format("%:z"))
}

/// A `SavedAt` back as local time: with an offset (Newtonsoft's form), or without one.
fn parse_date(text: &str) -> Option<NaiveDateTime> {
    if let Ok(at) = DateTime::parse_from_rfc3339(text) {
        return Some(at.with_timezone(&Local).naive_local());
    }
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f").ok()
}

/// The note's text, indented as `Formatting.Indented` writes it.
fn info_json(original_path: Option<&Path>, title: &str, at: DateTime<Local>) -> String {
    let info = Info { original_path: original_path.map(|p| p.to_string_lossy().into_owned()), title: title.to_owned(), saved_at: Some(json_date(at)) };
    serde_json::to_string_pretty(&info).unwrap_or_default()
}

/// A session folder's name: when it started and eight hex digits no other session has.
fn session_name() -> String {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.write_u32(std::process::id());
    format!("{}-{:08x}", Local::now().format("%Y%m%d-%H%M%S"), h.finish() as u32)
}

impl Recovery {
    /// The recovery folder beside the settings file, or under the system's temporary folder without one.
    pub(crate) fn new(settings_file_path: Option<&Path>) -> Self {
        let folder = settings_file_path.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_else(|| std::env::temp_dir().join("ShareX"));
        Self::in_folder(folder.join("PixelEditorRecovery"))
    }

    fn in_folder(root: PathBuf) -> Self {
        Self { root, entries: HashMap::new(), session: None, lock: None, next: 0, writing: None, removed: Vec::new(), fresh: Duration::from_secs(30) }
    }

    /// The copies still being written have ended (waiting at most `wait`): those that failed, or all of them when the
    /// thread panicked, are written again next time, and the copies removed meanwhile are deleted now.
    fn finish_writing(&mut self, wait: Duration) -> bool {
        let Some((handle, _)) = self.writing.as_ref() else { return true };
        let deadline = Instant::now() + wait;
        while !handle.is_finished() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Some((handle, names)) = self.writing.take() {
            let failed = handle.join().unwrap_or(names);
            for entry in self.entries.values_mut().filter(|e| failed.contains(&e.name)) {
                entry.state = None;
            }
        }
        for name in std::mem::take(&mut self.removed) {
            self.delete_copy(&name);
        }
        true
    }

    /// Deletes a copy and its note.
    fn delete_copy(&self, name: &str) {
        let Some(session) = &self.session else { return };
        let _ = std::fs::remove_file(session.join(format!("{name}{PROJECT_SUFFIX}")));
        let _ = std::fs::remove_file(session.join(format!("{name}{INFO_SUFFIX}")));
    }

    /// `Backup`: writes a copy of every sprite whose changes aren't saved and changed since its last copy, and removes
    /// the copies of saved sprites. The copies come from the history, whose pixels never change, and are written on a
    /// thread of their own; while one is writing, nothing new starts.
    pub(crate) fn backup<'a>(&mut self, views: impl IntoIterator<Item = (u64, &'a Sprite)>) {
        if !self.finish_writing(Duration::ZERO) {
            return;
        }
        let mut jobs = Vec::new();
        for (id, sprite) in views {
            if !sprite.is_dirty() {
                self.remove(id);
                continue;
            }
            let Some(state) = sprite.history().current_state() else { continue };
            if self.entries.get(&id).is_some_and(|e| e.state.as_ref().is_some_and(|s| Arc::ptr_eq(s, state))) {
                continue;
            }
            if self.ensure_session().is_none() {
                continue;
            }
            let name = match self.entries.get(&id) {
                Some(entry) => entry.name.clone(),
                None => {
                    self.next += 1;
                    format!("{:03}", self.next)
                }
            };
            self.entries.insert(id, Entry { name: name.clone(), state: Some(state.clone()) });
            let info = info_json(sprite.file_path.as_deref(), &sprite.title, Local::now());
            jobs.push(Job { name, state: state.clone(), title: sprite.title.clone(), file_path: sprite.file_path.clone(), info });
        }
        let Some(session) = self.session.clone().filter(|_| !jobs.is_empty()) else { return };
        let names: Vec<String> = jobs.iter().map(|j| j.name.clone()).collect();
        self.writing = std::thread::Builder::new()
            .name("pixel-editor-recovery".into())
            .stack_size(sharex_ui::large_stack::STACK_SIZE)
            .spawn(move || {
                let mut failed = Vec::new();
                for job in jobs {
                    // A failed copy never interrupts editing; the next backup tries again.
                    if write_copy(&session, &job).is_err() {
                        failed.push(job.name);
                    }
                }
                failed
            })
            .ok()
            .map(|handle| (handle, names));
    }

    /// Waits for copies still being written (`Flush`), at most ten seconds; [`Self::dispose`] waits the same way.
    #[cfg(test)]
    fn flush(&mut self) {
        self.finish_writing(Duration::from_secs(10));
    }

    /// `Remove`: deletes the copy of a sprite that was saved or closed; while copies are being written, once they are
    /// (names only grow, so a late delete never meets a newer copy).
    pub(crate) fn remove(&mut self, id: u64) {
        if self.session.is_none() {
            return;
        }
        let Some(entry) = self.entries.remove(&id) else { return };
        if self.finish_writing(Duration::ZERO) {
            self.delete_copy(&entry.name);
        } else {
            self.removed.push(entry.name);
        }
    }

    /// `FindAbandoned`: the copies written by editors that are no longer running, and the folders they were found in
    /// (to discard just those, [`Self::discard_abandoned`]).
    pub(crate) fn find_abandoned(&self) -> (Vec<RecoveredSprite>, Vec<PathBuf>) {
        let mut found = Vec::new();
        let folders = self.abandoned_sessions();
        for folder in &folders {
            let Ok(files) = std::fs::read_dir(folder) else { continue };
            let mut projects: Vec<PathBuf> = files.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(PROJECT_SUFFIX)).collect();
            projects.sort();
            for project in projects {
                let info_path = project.with_extension(&INFO_SUFFIX[1..]);
                let info: Info = std::fs::read_to_string(&info_path).ok().and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()).unwrap_or_default();
                let saved_at = info.saved_at.as_deref().and_then(parse_date).or_else(|| {
                    let modified = std::fs::metadata(&project).and_then(|m| m.modified()).ok()?;
                    Some(DateTime::<Local>::from(modified).naive_local())
                });
                let Some(saved_at) = saved_at else { continue };
                found.push(RecoveredSprite { project_path: project, original_path: info.original_path.filter(|p| !p.is_empty()), title: info.title, saved_at });
            }
        }
        (found, folders)
    }

    /// `DiscardAbandoned`, for the folders that were offered: each is deleted unless an editor holds it by now. A
    /// folder that became abandoned while the question was open is left for the next start, which offers it.
    pub(crate) fn discard_abandoned(&self, folders: &[PathBuf]) {
        for folder in folders {
            if !crate::sys::is_locked(&folder.join(LOCK_NAME)) {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
    }

    /// `Dispose`: ends the session after a normal close; nothing needs recovering. Copies still being written after
    /// ten seconds are left to their thread, which deletes the session (still locked) once it ends.
    pub(crate) fn dispose(&mut self) {
        let finished = self.finish_writing(Duration::from_secs(10));
        let lock = self.lock.take();
        if let Some(session) = self.session.take() {
            match self.writing.take() {
                Some((handle, _)) if !finished => {
                    let _ = std::thread::Builder::new().name("pixel-editor-recovery-end".into()).spawn(move || {
                        let _ = handle.join();
                        // The copies go while the lock still guards them; then the lock, then the folder (Windows can't
                        // delete the lock file while it is open).
                        let _ = std::fs::remove_dir_all(&session);
                        drop(lock);
                        let _ = std::fs::remove_dir_all(&session);
                    });
                }
                _ => {
                    // The lock first: Windows deletes it as its handle closes, and the folder can't go before it.
                    drop(lock);
                    let _ = std::fs::remove_dir_all(session);
                }
            }
        }
        self.entries.clear();
        self.removed.clear();
    }

    /// The session folders under the root that no running editor holds: not this one, its lock not held, and not
    /// made in the last 30 seconds without a lock yet.
    fn abandoned_sessions(&self) -> Vec<PathBuf> {
        let Ok(dirs) = std::fs::read_dir(&self.root) else { return Vec::new() };
        let own = self.session.as_ref().map(|s| s.to_string_lossy().to_lowercase());
        let mut folders: Vec<PathBuf> = dirs.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        folders.sort();
        folders
            .into_iter()
            .filter(|folder| own.as_deref() != Some(folder.to_string_lossy().to_lowercase().as_str()))
            .filter(|folder| {
                let lock = folder.join(LOCK_NAME);
                if crate::sys::is_locked(&lock) {
                    return false;
                }
                let new = std::fs::metadata(folder).and_then(|m| m.created().or_else(|_| m.modified())).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < self.fresh));
                lock.exists() || !new
            })
            .collect()
    }

    /// The session folder, made with its lock the first time it's needed (`EnsureSession`).
    fn ensure_session(&mut self) -> Option<PathBuf> {
        if let Some(session) = &self.session {
            return Some(session.clone());
        }
        let session = self.root.join(session_name());
        std::fs::create_dir_all(&session).ok()?;
        match crate::sys::hold_lock(&session.join(LOCK_NAME)) {
            Ok(lock) => self.lock = Some(lock),
            // A folder without its lock would be taken as abandoned.
            Err(_) => {
                let _ = std::fs::remove_dir_all(&session);
                return None;
            }
        }
        self.session = Some(session.clone());
        Some(session)
    }

    #[cfg(test)]
    fn session(&self) -> Option<&Path> {
        self.session.as_deref()
    }
}

impl crate::window::PixelEditorWindow {
    /// `RestartAutoSave`: the timer that keeps the copies, every `AutoSaveMinutes` (none at 0), started again.
    pub(crate) fn restart_auto_save(&mut self, cx: &mut gpui::Context<Self>) {
        self.auto_save_generation += 1;
        let minutes = self.editor.settings.auto_save_minutes;
        if minutes <= 0 {
            return;
        }
        let generation = self.auto_save_generation;
        let every = Duration::from_secs(minutes as u64 * 60);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(every).await;
                let running = this.update(cx, |v, _| {
                    if v.auto_save_generation != generation {
                        return false;
                    }
                    v.backup_sprites();
                    true
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// `BackupSprites`: copies the unsaved sprites, but not during a stroke or long work, so a copy never holds half
    /// an edit.
    pub(crate) fn backup_sprites(&mut self) {
        if self.is_busy() || self.canvas.tool_down {
            return;
        }
        let views: Vec<(u64, &Sprite)> = self.editor.views().iter().map(|v| (v.id(), &v.sprite)).collect();
        self.recovery.backup(views);
    }

    /// `RestoreRecoveredAsync`: offers to open again the sprites an editor that didn't close normally hadn't saved;
    /// either way their copies go, unless the question is cancelled.
    pub(crate) fn restore_recovered(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        use sharex_l10n::{pixel_editor as s, tr};
        let (found, folders) = self.recovery.find_abandoned();
        if found.is_empty() {
            // Folders left with no copy (every sprite was saved or closed before the crash) go quietly.
            self.recovery.discard_abandoned(&folders);
            return;
        }
        let names: Vec<String> = found
            .iter()
            .take(8)
            .map(|r| {
                let name = match r.original_path.as_deref() {
                    Some(path) => Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    None => r.title.clone(),
                };
                format!("\u{2022} {name} ({})", sharex_core::locale::short_date_time(&r.saved_at))
            })
            .collect();
        let text = format!("{}\n\n{}", tr(s::Recovery_Prompt).replace("{0}", &found.len().to_string()), names.join("\n"));
        let view = cx.entity().downgrade();
        let owner = window.window_handle();
        sharex_photo_editor_ui::dialogs::confirm(
            owner,
            tr(s::Window_Name).to_owned(),
            text,
            Some(tr(s::Recovery_Restore).to_owned()),
            Some(tr(s::Recovery_Discard).to_owned()),
            true,
            move |answer, cx| {
                let Some(restore) = answer else { return };
                let _ = view.update(cx, |v, cx| {
                    let mut restored = 0;
                    if restore {
                        for item in &found {
                            let Ok(mut sprite) = project::load_project(&item.project_path) else { continue };
                            sprite.file_path = item.original_path.as_ref().map(PathBuf::from);
                            if !item.title.is_empty() {
                                sprite.title = item.title.clone();
                            }
                            v.open_sprite(sprite, Some(tr(s::History_Recovered)));
                            if let Some(sprite) = v.editor.sprite_mut() {
                                sprite.history_mut().mark_modified();
                            }
                            restored += 1;
                        }
                    }
                    v.recovery.discard_abandoned(&folders);
                    if restored > 0 {
                        v.after_tool(cx);
                        v.backup_sprites();
                    }
                    cx.notify();
                });
            },
            cx,
        );
    }
}

/// Writes one copy: the project through a temporary file, then its note.
fn write_copy(session: &Path, job: &Job) -> anyhow::Result<()> {
    let mut copy = Sprite::new(job.state.width, job.state.height);
    copy.restore(&job.state);
    copy.title = job.title.clone();
    copy.file_path = job.file_path.clone();
    let project_path = session.join(format!("{}{PROJECT_SUFFIX}", job.name));
    let temp = session.join(format!("{}{PROJECT_SUFFIX}.tmp", job.name));
    project::save_project(&copy, &temp)?;
    std::fs::rename(&temp, &project_path)?;
    std::fs::write(session.join(format!("{}{INFO_SUFFIX}", job.name)), &job.info)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("sharex-pe-recovery-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    fn dirty_sprite(title: &str) -> Sprite {
        let mut sprite = Sprite::create(4, 4, title, "Layer 1", 0xFF00_00FF);
        sprite.init_history("Open");
        sprite.history_mut().mark_modified();
        sprite
    }

    #[test]
    fn unsaved_sprites_are_copied_once_per_change_and_found_after_a_crash() {
        let root = temp_root("crash");
        let mut first = Recovery::in_folder(root.clone());
        let dirty = dirty_sprite("Sketch");
        let mut clean = dirty_sprite("Clean");
        clean.history_mut().mark_saved();
        first.backup([(1, &dirty), (2, &clean)]);
        first.flush();
        let session = first.session().unwrap().to_path_buf();
        assert!(session.join("001.sxpixel").exists() && session.join("001.json").exists());
        assert!(!session.join("002.sxpixel").exists());
        // The same state isn't written again.
        let written = std::fs::metadata(session.join("001.sxpixel")).unwrap().modified().unwrap();
        first.backup([(1, &dirty)]);
        first.flush();
        assert_eq!(std::fs::metadata(session.join("001.sxpixel")).unwrap().modified().unwrap(), written);
        // While this editor runs, its own session isn't abandoned, to it or to another.
        assert!(first.find_abandoned().0.is_empty());
        let mut other = Recovery::in_folder(root.clone());
        assert!(other.find_abandoned().0.is_empty());
        // (The folder was just made; on Windows the lock file goes with its handle.)
        other.fresh = Duration::ZERO;
        // A crash: the lock goes with the process; the copies stay.
        first.lock = None;
        let (found, folders) = other.find_abandoned();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].title.as_str(), found[0].original_path.as_deref()), ("Sketch", None));
        let restored = project::load_project(&found[0].project_path).unwrap();
        assert_eq!((restored.width(), restored.height()), (4, 4));
        // A folder abandoned after the question was asked isn't discarded with the ones it offered.
        let late = root.join("20261130-000000-late");
        std::fs::create_dir_all(&late).unwrap();
        other.discard_abandoned(&folders);
        assert!(!session.exists() && late.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn saving_or_closing_removes_the_copy_and_a_normal_close_removes_the_session() {
        let root = temp_root("close");
        let mut recovery = Recovery::in_folder(root.clone());
        let mut sprite = dirty_sprite("A");
        recovery.backup([(7, &sprite)]);
        recovery.flush();
        let session = recovery.session().unwrap().to_path_buf();
        assert!(session.join("001.sxpixel").exists());
        sprite.history_mut().mark_saved();
        recovery.backup([(7, &sprite)]);
        assert!(!session.join("001.sxpixel").exists() && !session.join("001.json").exists());
        let other = dirty_sprite("B");
        recovery.backup([(8, &other)]);
        recovery.flush();
        recovery.remove(8);
        assert!(!session.join("002.sxpixel").exists());
        recovery.dispose();
        assert!(!session.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_copy_removed_while_it_is_being_written_is_deleted_once_the_writing_ends() {
        let root = temp_root("race");
        let mut recovery = Recovery::in_folder(root.clone());
        let session = recovery.ensure_session().unwrap();
        recovery.entries.insert(1, Entry { name: "001".into(), state: None });
        // A writer that is still busy when the sprite is closed, then writes its copy.
        let s2 = session.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            std::fs::write(s2.join("001.sxpixel"), b"x").unwrap();
            std::fs::write(s2.join("001.json"), b"{}").unwrap();
            Vec::new()
        });
        recovery.writing = Some((handle, vec!["001".into()]));
        recovery.remove(1);
        recovery.flush();
        assert!(!session.join("001.sxpixel").exists() && !session.join("001.json").exists());
        recovery.dispose();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_note_is_newtonsofts_and_reads_back() {
        let at = DateTime::parse_from_rfc3339("2026-11-30T07:42:10.5+00:00").unwrap().with_timezone(&Local);
        let json = info_json(Some(Path::new("C:/art/cat.png")), "cat", at);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["OriginalPath"], "C:/art/cat.png");
        assert_eq!(value["Title"], "cat");
        let saved = value["SavedAt"].as_str().unwrap();
        assert!(saved.contains(".5") && !saved.contains(".50"));
        assert_eq!(parse_date(saved), Some(at.naive_local()));
        // C#'s note without a fraction, and one with no offset.
        assert!(parse_date("2026-11-30T07:42:10+01:00").is_some());
        assert!(parse_date("2026-11-30T07:42:10.1234567").is_some());
        // A note as C# writes it (Newtonsoft, seven fraction digits and the offset, CRLF).
        let csharp: Info = serde_json::from_str("{\r\n  \"OriginalPath\": \"C:\\\\art\\\\cat.png\",\r\n  \"Title\": \"cat\",\r\n  \"SavedAt\": \"2026-11-30T07:42:10.1234567+01:00\"\r\n}").unwrap();
        assert_eq!((csharp.original_path.as_deref(), csharp.title.as_str()), (Some("C:\\art\\cat.png"), "cat"));
        assert!(parse_date(csharp.saved_at.as_deref().unwrap()).is_some());
        let none: Info = serde_json::from_str(r#"{"OriginalPath":null,"Title":"x","SavedAt":"2026-11-30T07:42:10Z"}"#).unwrap();
        assert_eq!(none.original_path, None);
    }
}
