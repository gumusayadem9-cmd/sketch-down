//! Copies of unsaved work, written now and then and offered after a crash.
//!
//! Each running program has a number of its own. `N.lock` is locked for as long as it
//! runs, `N.skd` is the copy and `N.json` says which file it is of. A copy whose lock can
//! be taken was left behind.

use super::App;
use crate::doc::Doc;
use eframe::egui::{Context, Id, Modal, Ui};
use serde_json::{Value, json};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const EVERY: Duration = Duration::from_secs(120);

/// Work that was left behind.
pub struct Left {
    stem: PathBuf,
    /// The file it is of, if it was ever saved.
    path: Option<PathBuf>,
    /// Seconds since 1970.
    time: u64,
}

#[derive(Default)]
pub struct Recovery {
    /// Absent in tests and when nothing can be written.
    own: Option<(PathBuf, File)>,
    pub left: Vec<Left>,
    /// When the first change was made that is not in the copy.
    since: Option<Instant>,
    writing: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    /// Counts the copies that became needless, so that one still being written is not kept.
    settled: Arc<Mutex<u64>>,
}

fn with(stem: &Path, ending: &str) -> PathBuf {
    stem.with_extension(ending)
}
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs())
}
fn forget(stem: &Path) {
    for e in ["skd", "json", "skd.tmp", "lock"] {
        _ = fs::remove_file(with(stem, e));
    }
}

impl Recovery {
    pub fn new(dir: &Path) -> Self {
        let left = Self::search(dir);
        let stem = dir.join(format!("{}-{}", now(), std::process::id()));
        let lock = || {
            fs::create_dir_all(dir)?;
            let f = File::create(with(&stem, "lock"))?;
            // Some network drives know no locks; then there is only the risk of being asked needlessly.
            _ = f.try_lock();
            Ok::<File, std::io::Error>(f)
        };
        Self { own: lock().ok().map(|f| (stem.clone(), f)), left, ..Self::default() }
    }
    fn search(dir: &Path) -> Vec<Left> {
        let mut out = vec![];
        for p in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.extension().is_none_or(|e| e != "lock") {
                continue;
            }
            let held = File::open(&p).is_ok_and(|f| matches!(f.try_lock(), Err(TryLockError::WouldBlock)));
            if held {
                continue;
            }
            let stem = p.with_extension("");
            if !with(&stem, "skd").is_file() {
                forget(&stem);
                continue;
            }
            let about: Value = fs::read_to_string(with(&stem, "json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
            let path = about["path"].as_str().map(PathBuf::from);
            out.push(Left { stem, path, time: about["time"].as_u64().unwrap_or(0) });
        }
        out.sort_by_key(|l| std::cmp::Reverse(l.time));
        out
    }
    /// The document differs from the copy.
    pub fn changed(&mut self) {
        self.since.get_or_insert_with(Instant::now);
    }
    /// The copy is no longer needed.
    pub fn settled(&mut self) {
        self.since = None;
        if let Some((stem, _)) = &self.own {
            let mut n = self.settled.lock().unwrap_or_else(|e| e.into_inner());
            *n += 1;
            _ = fs::remove_file(with(stem, "skd"));
        }
    }
    pub fn close(&mut self) {
        if let Some((stem, _)) = self.own.take() {
            forget(&stem);
        }
    }
    fn write(&mut self, doc: &Doc, path: Option<&Path>) {
        let Some((stem, _)) = &self.own else { return };
        if self.writing.swap(true, Ordering::Relaxed) {
            return;
        }
        self.since = None;
        let about = json!({"path": path.and_then(Path::to_str), "time": now()}).to_string();
        let (doc, stem, writing, failed) = (doc.clone(), stem.clone(), self.writing.clone(), self.failed.clone());
        let settled = self.settled.clone();
        let started = *settled.lock().unwrap_or_else(|e| e.into_inner());
        std::thread::spawn(move || {
            let tmp = with(&stem, "skd.tmp");
            let done = doc.to_json().map_err(std::io::Error::other).and_then(|s| fs::write(&tmp, s));
            let n = settled.lock().unwrap_or_else(|e| e.into_inner());
            // If the work was saved and the program closed meanwhile, the lock is gone.
            let wanted = *n == started && with(&stem, "lock").exists();
            let kept = wanted
                && done.is_ok()
                && fs::write(with(&stem, "json"), about).is_ok()
                && fs::rename(&tmp, with(&stem, "skd")).is_ok();
            if !kept {
                _ = fs::remove_file(&tmp);
                failed.store(wanted, Ordering::Relaxed);
            }
            writing.store(false, Ordering::Relaxed);
        });
    }
}

impl App {
    /// Something changed that is not in the file yet.
    pub fn unsaved_change(&mut self) {
        self.dirty = true;
        self.recovery.changed();
    }
    pub fn autosave(&mut self, ctx: &Context) {
        if self.recovery.failed.swap(false, Ordering::Relaxed) {
            self.recovery.changed();
        }
        let Some(since) = self.recovery.since.filter(|_| self.dirty) else { return };
        let age = since.elapsed();
        if age < EVERY {
            ctx.request_repaint_after(EVERY - age);
        } else if self.tool().busy() {
            // Not a half-finished preview.
            ctx.request_repaint_after(Duration::from_secs(5));
        } else {
            let mut doc = self.doc.clone();
            doc.units = Some(self.unit);
            self.recovery.write(&doc, self.path.as_deref());
        }
    }

    pub fn recovery_dialog(&mut self, ctx: &Context) {
        if self.recovery.left.is_empty() {
            return;
        }
        // Closing it keeps the copies for the next start.
        if Modal::new(Id::unique("recovery")).show(ctx, |ui| self.left_behind(ui)).should_close() {
            self.recovery.left.clear();
        }
    }
    fn left_behind(&mut self, ui: &mut Ui) {
        ui.set_width(440.0);
        ui.heading(self.t("Kaydedilmemiş çalışma bulundu", "Unsaved work was found"));
        ui.label(self.t("Program son seferinde beklenmedik biçimde kapanmış.", "The program ended unexpectedly last time."));
        ui.add_space(8.0);
        let (mut take, mut drop) = (None, None);
        for (i, l) in self.recovery.left.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.button(self.t("Kurtar", "Recover")).clicked() {
                    take = Some(i);
                }
                if ui.button(self.t("Sil", "Delete")).clicked() {
                    drop = Some(i);
                }
                let name = l.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                ui.label(name.unwrap_or_else(|| self.t("Adsız", "Untitled").into()));
                ui.weak(self.ago(now().saturating_sub(l.time)));
            });
        }
        ui.add_space(8.0);
        if ui.button(self.t("Sonra sor", "Ask later")).clicked() {
            self.recovery.left.clear();
        }
        if let Some(i) = drop {
            forget(&self.recovery.left.remove(i).stem);
        } else if let Some(i) = take {
            self.recover(i);
        }
    }
    fn ago(&self, seconds: u64) -> String {
        let (n, tr, en) = match seconds / 60 {
            m @ 0..60 => (m, "dakika önce", "minutes ago"),
            m @ 60..2880 => (m / 60, "saat önce", "hours ago"),
            m => (m / 1440, "gün önce", "days ago"),
        };
        format!("{n} {}", self.t(tr, en))
    }
    fn recover(&mut self, i: usize) {
        let l = self.recovery.left.remove(i);
        match fs::read_to_string(with(&l.stem, "skd")).map_err(|e| e.to_string()).and_then(|s| Doc::from_json(&s)) {
            Ok(d) => {
                self.start_with(d);
                self.path = l.path;
                self.unsaved_change();
                // From here on it is this program's copy, so that it is never without one.
                if let Some((own, _)) = &self.recovery.own {
                    let moved = ["json", "skd"].iter().all(|e| fs::rename(with(&l.stem, e), with(own, e)).is_ok() || *e == "json");
                    if moved {
                        forget(&l.stem);
                    }
                }
                self.recovery.left.clear();
            }
            Err(e) => self.note = format!("{}: {e}", self.t("Açılamadı", "Could not open")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::tests::grouped;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.0);
        }
    }
    fn wait(r: &Recovery) {
        while r.writing.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn files(d: &Dir) -> usize {
        fs::read_dir(&d.0).unwrap().count()
    }

    #[test]
    fn work_survives_a_crash_and_goes_with_a_save() {
        let dir = Dir(std::env::temp_dir().join(format!("sketch-down-left-{}", std::process::id())));
        let mut a = App::headless();
        a.recovery = Recovery::new(&dir.0);
        assert!(a.recovery.left.is_empty());
        a.doc = grouped(true);
        a.path = Some(dir.0.join("ev.skd"));
        a.unsaved_change();
        a.autosave(&Context::default());
        assert!(a.recovery.since.is_some(), "not before its time");
        a.recovery.since = Instant::now().checked_sub(EVERY);
        a.autosave(&Context::default());
        wait(&a.recovery);
        // While it runs, nobody else is offered the copy.
        assert!(Recovery::search(&dir.0).is_empty());

        // A crash lets go of the lock but removes nothing.
        let (stem, lock) = a.recovery.own.take().unwrap();
        std::mem::drop(lock);
        // Two within a second would get the same name.
        let moved = dir.0.join("1-1");
        ["skd", "json", "lock"].iter().for_each(|e| fs::rename(with(&stem, e), with(&moved, e)).unwrap());

        let mut b = App::headless();
        b.recovery = Recovery::new(&dir.0);
        assert!(b.recovery.left.len() == 1 && b.modal());
        b.recover(0);
        assert!(b.dirty && !b.modal() && b.doc.insts.len() == 1);
        assert_eq!(b.path, Some(dir.0.join("ev.skd")));
        // Until it is saved, there is still a copy.
        assert!(with(&b.recovery.own.as_ref().unwrap().0, "skd").is_file());
        assert!(b.save(false));
        assert!(!with(&b.recovery.own.as_ref().unwrap().0, "skd").exists());
        b.recovery.close();
        assert_eq!(files(&dir), 1);
    }

    #[test]
    fn a_copy_still_being_written_goes_with_a_save_too() {
        let dir = Dir(std::env::temp_dir().join(format!("sketch-down-race-{}", std::process::id())));
        let mut r = Recovery::new(&dir.0);
        r.write(&grouped(true), None);
        r.settled();
        wait(&r);
        assert!(!with(&r.own.as_ref().unwrap().0, "skd").exists(), "an older copy than the file is left");
        r.write(&grouped(true), None);
        wait(&r);
        assert!(with(&r.own.as_ref().unwrap().0, "skd").exists());
        r.close();
    }

    #[test]
    fn a_copy_that_could_not_be_written_is_tried_again() {
        let dir = Dir(std::env::temp_dir().join(format!("sketch-down-full-{}", std::process::id())));
        let mut a = App::headless();
        a.recovery = Recovery::new(&dir.0);
        a.unsaved_change();
        // A directory in its place cannot be written to.
        let tmp = with(&a.recovery.own.as_ref().unwrap().0, "skd.tmp");
        fs::create_dir_all(tmp.join("x")).unwrap();
        a.recovery.since = Instant::now().checked_sub(EVERY);
        a.autosave(&Context::default());
        wait(&a.recovery);
        a.autosave(&Context::default());
        assert!(a.recovery.since.is_some(), "never written again without another change");
    }

    #[test]
    fn every_change_reaches_the_copy() {
        let mut a = App::headless();
        a.tag_anew();
        a.recovery.since = None;
        let id = a.doc.tags.list[0].id;
        a.colour_tag(id, [1, 2, 3]);
        assert!(a.recovery.since.take().is_some());
        a.set_units(crate::units::Units { unit: crate::units::Unit::Mm, ..a.unit });
        assert!(a.recovery.since.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_a_link_keeps_it() {
        let dir = Dir(std::env::temp_dir().join(format!("sketch-down-link-{}", std::process::id())));
        fs::create_dir_all(dir.0.join("real")).unwrap();
        let (real, link) = (dir.0.join("real/ev.skd"), dir.0.join("ev.skd"));
        fs::write(&real, "old").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut a = App::headless();
        a.doc = grouped(true);
        a.path = Some(link.clone());
        assert!(a.save(false));
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(Doc::from_json(&fs::read_to_string(&real).unwrap()).is_ok_and(|d| d.insts.len() == 1));
    }

    #[test]
    fn damaged_copies_do_not_stop_the_start() {
        let dir = Dir(std::env::temp_dir().join(format!("sketch-down-bad-{}", std::process::id())));
        fs::create_dir_all(&dir.0).unwrap();
        for (name, text) in [("2-2.lock", ""), ("2-2.skd", "{nonsense"), ("2-2.json", "[1"), ("3-3.lock", ""), ("x", "")] {
            fs::write(dir.0.join(name), text).unwrap();
        }
        let mut a = App::headless();
        a.recovery = Recovery::new(&dir.0);
        assert_eq!(a.recovery.left.len(), 1);
        a.recover(0);
        assert!(!a.note.is_empty() && !a.dirty && a.doc.is_empty());
    }
}
