//! Copying and moving, with progress, pause, cancel and a question per name already taken.
//!
//! Nothing is lost halfway: a file is written next to its place under a temporary name and
//! renamed once whole, so a cancelled copy leaves no half file and a replaced one stays until
//! the new one is complete. A move to another disk removes each original only after its copy.

use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::SystemTime;

use horreo_core::name;

/// Bytes copied between two looks at cancel and pause.
const CHUNK: u64 = 8 * 1024 * 1024;
/// What a file is called while it is being written.
const PARTIAL_SUFFIX: &str = ".horreo-part";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    Move,
}

/// What dropping `source` on `folder` does without a key: a move inside a disk, a copy to another.
pub fn drop_action(source: &Path, folder: &Path) -> Action {
    match same_device(source, folder) {
        true => Action::Move,
        false => Action::Copy,
    }
}

/// What to transfer, and the folder it goes into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub action: Action,
    pub sources: Vec<PathBuf>,
    pub destination: PathBuf,
}

/// A name already taken in the destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub source: Side,
    pub existing: Side,
}

/// One of the two files of a [`Conflict`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Side {
    pub path: PathBuf,
    pub folder: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

impl Conflict {
    /// A file never replaces a folder, nor the other way round.
    pub fn can_replace(&self) -> bool {
        self.source.folder == self.existing.folder
    }
}

/// The answer to a [`Conflict`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Skip,
    Replace,
    KeepBoth,
}

/// One item that could not be transferred.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub path: PathBuf,
    pub message: String,
}

/// How a transfer ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Where each source ended, for the ones transferred whole without replacing nor joining
    /// anything: what Undo can take back.
    pub placed: Vec<(PathBuf, PathBuf)>,
    pub skipped: usize,
    pub failures: Vec<Failure>,
    pub cancelled: bool,
}

/// The progress of a transfer and its brakes, shared between the thread that copies and the
/// window.
#[derive(Debug, Default)]
pub struct Control {
    cancelled: AtomicBool,
    paused: Mutex<bool>,
    resumed: Condvar,
    bytes_total: AtomicU64,
    bytes_done: AtomicU64,
    files_total: AtomicU64,
    files_done: AtomicU64,
}

impl Control {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.set_paused(false);
    }

    /// Adds to what there is to do.
    pub(crate) fn expect(&self, bytes: u64, files: u64) {
        self.bytes_total.fetch_add(bytes, Ordering::Relaxed);
        self.files_total.fetch_add(files, Ordering::Relaxed);
    }

    /// Adds to what is done.
    pub(crate) fn advance(&self, bytes: u64, files: u64) {
        self.bytes_done.fetch_add(bytes, Ordering::Relaxed);
        self.files_done.fetch_add(files, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, paused: bool) {
        *self.paused.lock().unwrap_or_else(PoisonError::into_inner) = paused;
        self.resumed.notify_all();
    }

    pub fn is_paused(&self) -> bool {
        *self.paused.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Bytes copied and to copy. The total grows while the sources are being measured.
    pub fn bytes(&self) -> (u64, u64) {
        (
            self.bytes_done.load(Ordering::Relaxed),
            self.bytes_total.load(Ordering::Relaxed),
        )
    }

    /// Files done and to do.
    pub fn files(&self) -> (u64, u64) {
        (
            self.files_done.load(Ordering::Relaxed),
            self.files_total.load(Ordering::Relaxed),
        )
    }

    /// Waits while paused. `Err` once cancelled.
    pub(crate) fn checkpoint(&self) -> Result<(), Stop> {
        let mut paused = self.paused.lock().unwrap_or_else(PoisonError::into_inner);
        while *paused {
            paused = self
                .resumed
                .wait(paused)
                .unwrap_or_else(PoisonError::into_inner);
        }
        match self.is_cancelled() {
            true => Err(Stop::Cancelled),
            false => Ok(()),
        }
    }

    fn done(&self, bytes: u64, files: u64) {
        self.bytes_done.fetch_add(bytes, Ordering::Relaxed);
        self.files_done.fetch_add(files, Ordering::Relaxed);
    }
}

/// Why one item stopped.
pub(crate) enum Stop {
    Cancelled,
    Failed(io::Error),
}

impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Stop::Failed(error)
    }
}

/// What became of one item.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Placed {
    /// All of it is in a place that was free.
    Whole,
    /// It replaced or joined something, or part of it failed: Undo cannot take it back.
    Mixed,
    Skipped,
}

/// Runs `request`. `ask` answers each conflict and blocks until the user does; `None` cancels
/// everything. Two folders with the same name are joined without asking, and what is inside them
/// asks by itself.
pub fn transfer(
    request: &Request,
    control: &Control,
    ask: &mut dyn FnMut(&Conflict) -> Option<Choice>,
) -> Report {
    let mut job = Job {
        action: request.action,
        control,
        ask,
        report: Report::default(),
    };
    // A move inside one disk is only a rename: nothing to measure.
    let sizes: Vec<(u64, u64)> = request
        .sources
        .iter()
        .map(|source| {
            let (bytes, files) = match job.renames(source, &request.destination) {
                true => (0, 1),
                false => measure(source, control),
            };
            control.bytes_total.fetch_add(bytes, Ordering::Relaxed);
            control.files_total.fetch_add(files, Ordering::Relaxed);
            (bytes, files)
        })
        .collect();
    for (source, size) in request.sources.iter().zip(sizes) {
        let before = (control.bytes().0, control.files().0);
        match job.top_level(source, &request.destination) {
            Ok(()) => {}
            Err(Stop::Cancelled) => {
                job.report.cancelled = true;
                break;
            }
            Err(Stop::Failed(error)) => job.fail(source, &error),
        }
        // Skipped and failed items count as gone through, so the bar always reaches the end.
        control
            .bytes_done
            .store(before.0 + size.0, Ordering::Relaxed);
        control
            .files_done
            .store(before.1 + size.1, Ordering::Relaxed);
    }
    job.report
}

/// The bytes and the files under `path`. Links are not followed.
pub(crate) fn measure(path: &Path, control: &Control) -> (u64, u64) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return (0, 1);
    };
    if !metadata.is_dir() {
        return (
            if metadata.is_file() {
                metadata.len()
            } else {
                0
            },
            1,
        );
    }
    let mut total = (0, 0);
    if let Ok(items) = fs::read_dir(path) {
        for item in items.flatten() {
            if control.is_cancelled() {
                break;
            }
            let (bytes, files) = measure(&item.path(), control);
            total.0 += bytes;
            total.1 += files;
        }
    }
    total
}

struct Job<'a> {
    action: Action,
    control: &'a Control,
    ask: &'a mut dyn FnMut(&Conflict) -> Option<Choice>,
    report: Report,
}

impl Job<'_> {
    fn fail(&mut self, path: &Path, error: &io::Error) {
        // The paths are the user's: only the reason goes to the log.
        log::warn!("an item could not be transferred: {error}");
        self.report.failures.push(Failure {
            path: path.to_path_buf(),
            message: error.to_string(),
        });
    }

    /// Whether moving `source` into `folder` is a rename.
    fn renames(&self, source: &Path, folder: &Path) -> bool {
        self.action == Action::Move && same_device(source, folder)
    }

    /// One of the sources of the request.
    fn top_level(&mut self, source: &Path, folder: &Path) -> Result<(), Stop> {
        self.control.checkpoint()?;
        let metadata = fs::symlink_metadata(source)?;
        let name = source
            .file_name()
            .ok_or_else(|| io::Error::other("a whole disk cannot be copied"))?;
        if metadata.is_dir() && is_inside(folder, source) {
            return Err(io::Error::other("a folder cannot go inside itself").into());
        }
        let mut target = folder.join(name);
        if same_file(source, &target) {
            match self.action {
                // Already there.
                Action::Move => {
                    self.report.skipped += 1;
                    return Ok(());
                }
                // A copy in its own folder is a duplicate.
                Action::Copy => target = free_path(&target, metadata.is_dir()),
            }
        }
        match self.item(source, &metadata, &target)? {
            (Placed::Whole, target) => self.report.placed.push((source.to_path_buf(), target)),
            (Placed::Mixed | Placed::Skipped, _) => {}
        }
        Ok(())
    }

    /// Transfers one item to `target` and returns where it ended.
    fn item(
        &mut self,
        source: &Path,
        metadata: &Metadata,
        target: &Path,
    ) -> Result<(Placed, PathBuf), Stop> {
        self.control.checkpoint()?;
        let mut target = target.to_path_buf();
        let mut placed = Placed::Whole;
        if let Ok(existing) = fs::symlink_metadata(&target) {
            if metadata.is_dir() && existing.is_dir() {
                return Ok((self.join(source, metadata, &target)?, target));
            }
            let conflict = Conflict {
                source: side(source, metadata),
                existing: side(&target, &existing),
            };
            match (self.ask)(&conflict).ok_or(Stop::Cancelled)? {
                Choice::Skip => {
                    self.report.skipped += 1;
                    return Ok((Placed::Skipped, target));
                }
                Choice::Replace if conflict.can_replace() => placed = Placed::Mixed,
                Choice::Replace => {
                    let message = "a file and a folder cannot replace each other";
                    return Err(io::Error::other(message).into());
                }
                Choice::KeepBoth => target = free_path(&target, metadata.is_dir()),
            }
        }
        if self.action == Action::Move {
            match fs::rename(source, &target) {
                Ok(()) => {
                    self.control.done(0, 1);
                    return Ok((placed, target));
                }
                Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {}
                Err(error) => return Err(error.into()),
            }
        }
        if metadata.is_dir() {
            fs::create_dir(&target)?;
            let inside = self.children(source, &target)?;
            copy_attributes(metadata, &target);
            self.remove_source_folder(source);
            return Ok((
                if inside == Placed::Whole {
                    placed
                } else {
                    Placed::Mixed
                },
                target,
            ));
        }
        self.copy_file(source, metadata, &target)?;
        if self.action == Action::Move {
            fs::remove_file(source)?;
        }
        self.control.done(0, 1);
        Ok((placed, target))
    }

    /// Puts what `source` has into the folder `target`, which already exists.
    fn join(&mut self, source: &Path, _: &Metadata, target: &Path) -> Result<Placed, Stop> {
        self.children(source, target)?;
        self.remove_source_folder(source);
        Ok(Placed::Mixed)
    }

    /// Transfers each item of a folder. One that fails does not stop the others.
    fn children(&mut self, source: &Path, target: &Path) -> Result<Placed, Stop> {
        let mut all = Placed::Whole;
        for item in fs::read_dir(source)? {
            let path = item?.path();
            let Some(name) = path.file_name() else {
                continue;
            };
            let result = fs::symlink_metadata(&path)
                .map_err(Stop::from)
                .and_then(|metadata| self.item(&path, &metadata, &target.join(name)));
            match result {
                Ok((Placed::Whole, _)) => {}
                Ok(_) => all = Placed::Mixed,
                Err(Stop::Cancelled) => return Err(Stop::Cancelled),
                Err(Stop::Failed(error)) => {
                    all = Placed::Mixed;
                    self.fail(&path, &error);
                }
            }
        }
        Ok(all)
    }

    /// After a move, the folder left behind goes only when it is empty: what was skipped or
    /// failed is still in it.
    fn remove_source_folder(&self, source: &Path) {
        if self.action == Action::Move
            && let Err(error) = fs::remove_dir(source)
        {
            log::debug!("a moved folder stays: {error}");
        }
    }

    fn copy_file(&self, source: &Path, metadata: &Metadata, target: &Path) -> Result<(), Stop> {
        if metadata.is_symlink() {
            return replace_with(target, |partial| Ok(copy_link(source, partial)?));
        }
        // Reading a pipe or a device would wait forever.
        if !metadata.is_file() {
            return Err(io::Error::other("not a regular file").into());
        }
        replace_with(target, |partial| {
            let from = File::open(source)?;
            let mut to = File::options().write(true).create_new(true).open(partial)?;
            loop {
                self.control.checkpoint()?;
                // `io::copy` between files lets the kernel copy, which on btrfs and XFS shares
                // the blocks instead.
                let copied = io::copy(&mut (&from).take(CHUNK), &mut to)?;
                if copied == 0 {
                    break;
                }
                self.control.done(copied, 0);
            }
            drop(to);
            copy_attributes(metadata, partial);
            Ok(())
        })
    }
}

/// Writes `target` through a temporary neighbor, removed if anything fails.
fn replace_with(target: &Path, write: impl FnOnce(&Path) -> Result<(), Stop>) -> Result<(), Stop> {
    let partial = partial_path(target);
    let result = write(&partial).and_then(|()| Ok(fs::rename(&partial, target)?));
    if result.is_err()
        && let Err(error) = fs::remove_file(&partial)
        && error.kind() != io::ErrorKind::NotFound
    {
        log::warn!("a partial file could not be removed: {error}");
    }
    result
}

/// A free temporary name next to `target`. It does not grow from the target's name, which may
/// already be as long as the disk allows.
fn partial_path(target: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = std::process::id();
    loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = target.with_file_name(format!(".{id}-{number}{PARTIAL_SUFFIX}"));
        if fs::symlink_metadata(&path).is_err() {
            return path;
        }
    }
}

/// The modification time and the permissions, as far as the destination keeps them (a FAT disk
/// or a network folder may not).
fn copy_attributes(metadata: &Metadata, target: &Path) {
    if let Ok(modified) = metadata.modified() {
        // Windows opens a folder only with special flags, and its date is not worth it.
        let result = File::options()
            .write(!metadata.is_dir())
            .read(metadata.is_dir())
            .open(target)
            .and_then(|file| file.set_modified(modified));
        if let Err(error) = result {
            log::debug!("the date of a copy could not be kept: {error}");
        }
    }
    if let Err(error) = fs::set_permissions(target, metadata.permissions()) {
        log::debug!("the permissions of a copy could not be kept: {error}");
    }
}

#[cfg(unix)]
fn copy_link(source: &Path, target: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(source)?, target)
}

#[cfg(windows)]
fn copy_link(source: &Path, target: &Path) -> io::Result<()> {
    let to = fs::read_link(source)?;
    if fs::metadata(source).is_ok_and(|metadata| metadata.is_dir()) {
        std::os::windows::fs::symlink_dir(to, target)
    } else {
        std::os::windows::fs::symlink_file(to, target)
    }
}

/// The first free `name (2)` next to `path`.
pub(crate) fn free_path(path: &Path, folder: bool) -> PathBuf {
    let name = horreo_core::crumbs::name_of(path);
    let taken = |name: &str| fs::symlink_metadata(path.with_file_name(name)).is_ok();
    path.with_file_name(name::free(&name, folder, taken))
}

fn side(path: &Path, metadata: &Metadata) -> Side {
    Side {
        path: path.to_path_buf(),
        folder: metadata.is_dir(),
        size: metadata.len(),
        modified: metadata.modified().ok(),
    }
}

/// Whether `folder` is `parent` or inside it, whatever links their paths go through.
fn is_inside(folder: &Path, parent: &Path) -> bool {
    match (fs::canonicalize(folder), fs::canonicalize(parent)) {
        (Ok(folder), Ok(parent)) => folder.starts_with(parent),
        _ => folder.starts_with(parent),
    }
}

/// Whether both paths are the same item: the same name in the same folder.
fn same_file(a: &Path, b: &Path) -> bool {
    a.file_name() == b.file_name()
        && match (a.parent(), b.parent()) {
            (Some(a), Some(b)) => match (fs::canonicalize(a), fs::canonicalize(b)) {
                (Ok(a), Ok(b)) => a == b,
                _ => a == b,
            },
            _ => false,
        }
}

#[cfg(unix)]
pub(crate) fn same_device(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::symlink_metadata(a), fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev(),
        _ => false,
    }
}

#[cfg(windows)]
pub(crate) fn same_device(a: &Path, b: &Path) -> bool {
    let disk = |path: &Path| match path.components().next() {
        Some(std::path::Component::Prefix(prefix)) => {
            Some(prefix.as_os_str().to_string_lossy().to_uppercase())
        }
        _ => None,
    };
    disk(a).is_some() && disk(a) == disk(b)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use pretty_assertions::assert_eq;

    use super::*;

    struct Folders {
        _dir: tempfile::TempDir,
        from: PathBuf,
        to: PathBuf,
    }

    fn folders() -> Folders {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        fs::create_dir(&from).unwrap();
        fs::create_dir(&to).unwrap();
        Folders {
            _dir: dir,
            from,
            to,
        }
    }

    fn write(path: PathBuf, text: &str) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn read(path: impl AsRef<Path>) -> String {
        fs::read_to_string(path).unwrap()
    }

    fn run(
        action: Action,
        sources: &[&PathBuf],
        destination: &Path,
        choice: Option<Choice>,
    ) -> Report {
        let request = Request {
            action,
            sources: sources.iter().map(|path| path.to_path_buf()).collect(),
            destination: destination.to_path_buf(),
        };
        transfer(&request, &Control::default(), &mut |_| choice)
    }

    /// No test may leave a temporary file behind.
    fn no_partials(folder: &Path) {
        for item in fs::read_dir(folder).unwrap().flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            assert!(!name.ends_with(PARTIAL_SUFFIX), "left behind: {name}");
        }
    }

    #[test]
    fn a_folder_is_copied_with_everything_inside() {
        let f = folders();
        write(f.from.join("Trip/a.txt"), "a");
        let deep = write(f.from.join("Trip/Lisbon/b.txt"), "bb");
        let old = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        File::options()
            .write(true)
            .open(&deep)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let request = Request {
            action: Action::Copy,
            sources: vec![f.from.join("Trip")],
            destination: f.to.clone(),
        };
        let control = Control::default();
        let report = transfer(&request, &control, &mut |_| unreachable!());
        assert_eq!(read(f.to.join("Trip/Lisbon/b.txt")), "bb");
        let copied = fs::metadata(f.to.join("Trip/Lisbon/b.txt")).unwrap();
        assert_eq!(copied.modified().unwrap(), old);
        assert!(deep.exists());
        assert_eq!(control.bytes(), (3, 3));
        assert_eq!(control.files(), (2, 2));
        assert_eq!(
            report.placed,
            [(f.from.join("Trip"), f.to.join("Trip"))],
            "Undo can take it back"
        );
    }

    #[test]
    fn a_taken_name_is_skipped_replaced_or_kept_twice() {
        let f = folders();
        let source = write(f.from.join("a.txt"), "new");
        let existing = write(f.to.join("a.txt"), "old");

        let report = run(Action::Copy, &[&source], &f.to, Some(Choice::Skip));
        assert_eq!((report.skipped, read(&existing).as_str()), (1, "old"));

        let report = run(Action::Copy, &[&source], &f.to, Some(Choice::KeepBoth));
        assert_eq!(read(&existing), "old");
        assert_eq!(read(f.to.join("a (2).txt")), "new");
        assert_eq!(report.placed.len(), 1);

        let report = run(Action::Copy, &[&source], &f.to, Some(Choice::Replace));
        assert_eq!(read(&existing), "new");
        assert!(report.placed.is_empty(), "a replaced file cannot be undone");
        no_partials(&f.to);
    }

    #[test]
    fn closing_the_question_cancels_everything() {
        let f = folders();
        let first = write(f.from.join("a.txt"), "new");
        let second = write(f.from.join("b.txt"), "b");
        write(f.to.join("a.txt"), "old");
        let report = run(Action::Move, &[&first, &second], &f.to, None);
        assert!(report.cancelled);
        assert_eq!(read(f.to.join("a.txt")), "old");
        assert!(second.exists());
    }

    #[test]
    fn two_folders_with_the_same_name_are_joined() {
        let f = folders();
        write(f.from.join("Trip/new.txt"), "new");
        write(f.from.join("Trip/same.txt"), "source");
        write(f.to.join("Trip/same.txt"), "existing");
        write(f.to.join("Trip/old.txt"), "old");
        let trip = f.from.join("Trip");
        let report = run(Action::Move, &[&trip], &f.to, Some(Choice::Skip));
        assert_eq!(read(f.to.join("Trip/new.txt")), "new");
        assert_eq!(read(f.to.join("Trip/old.txt")), "old");
        assert_eq!(read(f.to.join("Trip/same.txt")), "existing");
        // What was skipped is still where it was.
        assert_eq!(read(trip.join("same.txt")), "source");
        assert!(!trip.join("new.txt").exists());
        assert!(report.placed.is_empty());
    }

    #[test]
    fn a_file_and_a_folder_never_replace_each_other() {
        let f = folders();
        let source = write(f.from.join("x"), "file");
        write(f.to.join("x/inside.txt"), "keep");
        let report = run(Action::Copy, &[&source], &f.to, Some(Choice::Replace));
        assert_eq!(report.failures.len(), 1);
        assert_eq!(read(f.to.join("x/inside.txt")), "keep");
    }

    #[test]
    fn a_folder_never_goes_inside_itself() {
        let f = folders();
        write(f.from.join("Trip/a.txt"), "a");
        let trip = f.from.join("Trip");
        fs::create_dir(trip.join("Inner")).unwrap();
        for action in [Action::Copy, Action::Move] {
            for destination in [trip.clone(), trip.join("Inner")] {
                let report = run(action, &[&trip], &destination, Some(Choice::Replace));
                assert_eq!(report.failures.len(), 1);
            }
        }
        assert_eq!(read(trip.join("a.txt")), "a");
    }

    #[test]
    fn in_its_own_folder_a_copy_is_a_duplicate_and_a_move_does_nothing() {
        let f = folders();
        let source = write(f.from.join("a.txt"), "a");
        run(Action::Copy, &[&source], &f.from, None);
        assert_eq!(read(f.from.join("a (2).txt")), "a");
        let report = run(Action::Move, &[&source], &f.from, None);
        assert_eq!(report.skipped, 1);
        assert_eq!(read(&source), "a");
    }

    #[test]
    fn one_failure_does_not_stop_the_rest() {
        let f = folders();
        let gone = f.from.join("gone.txt");
        let fine = write(f.from.join("b.txt"), "b");
        let report = run(Action::Copy, &[&gone, &fine], &f.to, None);
        assert_eq!(report.failures[0].path, gone);
        assert_eq!(read(f.to.join("b.txt")), "b");
    }

    #[test]
    fn a_cancelled_copy_leaves_nothing_half_written() {
        let f = folders();
        let source = write(f.from.join("a.txt"), "a");
        let request = Request {
            action: Action::Copy,
            sources: vec![source],
            destination: f.to.clone(),
        };
        let control = Control::default();
        control.set_paused(true);
        control.cancel();
        assert!(!control.is_paused(), "a paused copy can be cancelled");
        assert!(transfer(&request, &control, &mut |_| None).cancelled);
        assert_eq!(fs::read_dir(&f.to).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_copied_as_links_and_pipes_are_refused() {
        let f = folders();
        std::os::unix::fs::symlink("nowhere", f.from.join("link")).unwrap();
        let socket = f.from.join("socket");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let report = run(Action::Copy, &[&f.from.join("link"), &socket], &f.to, None);
        assert_eq!(
            fs::read_link(f.to.join("link")).unwrap(),
            Path::new("nowhere")
        );
        assert_eq!(report.failures.len(), 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_move_to_another_disk_copies_and_then_removes() {
        // `/dev/shm` is another file system wherever the temporary folder is a disk.
        let f = folders();
        let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        if same_device(&f.from, other.path()) {
            return;
        }
        write(f.from.join("Trip/a.txt"), "a");
        let trip = f.from.join("Trip");
        let report = run(Action::Move, &[&trip], other.path(), None);
        assert_eq!(read(other.path().join("Trip/a.txt")), "a");
        assert!(!trip.exists());
        assert_eq!(report.placed.len(), 1);
    }
}
