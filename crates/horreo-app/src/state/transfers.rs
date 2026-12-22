//! What is being copied, moved and compressed, and how fast.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use horreo_core::crumbs::name_of;
use horreo_fs::{Action, Control, Report, Request};
use rust_i18n::t;

use super::format;
use super::locale::plural;
use super::place::Place;

/// A job this short is never listed: it ends before anyone looks.
pub const SHORT: Duration = Duration::from_millis(800);

/// Something that takes time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    Transfer(Request),
    /// The items, the folder and the name of the archive, without `.zip`.
    Compress(Vec<PathBuf>, PathBuf, String),
}

impl Work {
    /// The folder it writes to.
    pub fn destination(&self) -> &Path {
        match self {
            Work::Transfer(request) => &request.destination,
            Work::Compress(_, folder, _) => folder,
        }
    }

    /// `Copying 214 items to photos`, or what was done once it ended.
    pub fn title(&self, ended: bool) -> String {
        let (key, count) = match (self, ended) {
            (Work::Compress(_, _, name), false) => {
                return t!("transfer.compressing", name = name).into_owned();
            }
            (Work::Compress(_, _, name), true) => {
                return t!("transfer.compressed", name = name).into_owned();
            }
            (Work::Transfer(request), ended) => (
                match (request.action, ended) {
                    (Action::Copy, false) => "transfer.copying",
                    (Action::Copy, true) => "transfer.copied",
                    (Action::Move, false) => "transfer.moving",
                    (Action::Move, true) => "transfer.moved",
                },
                request.sources.len(),
            ),
        };
        let folder = Place::Folder(self.destination().to_path_buf()).name();
        plural(key, count).replace("%{folder}", &folder)
    }
}

/// How a job is going.
#[derive(Debug)]
pub enum Progress {
    Running,
    Done(Report),
}

/// One job.
pub struct Job {
    pub id: u64,
    pub work: Work,
    pub control: Arc<Control>,
    pub progress: Progress,
    started: Instant,
    speed: Speed,
}

impl Job {
    pub fn is_running(&self) -> bool {
        matches!(self.progress, Progress::Running)
    }

    pub fn is_short(&self, now: Instant) -> bool {
        now.duration_since(self.started) < SHORT
    }

    /// How much is done, from 0 to 1. By files when there are no bytes to count.
    pub fn fraction(&self) -> f32 {
        let (done, total) = match self.control.bytes() {
            (_, 0) => self.control.files(),
            bytes => bytes,
        };
        match total {
            0 => 0.0,
            total => (done as f64 / total as f64) as f32,
        }
    }

    /// `3.1 GB of 5.0 GB, 86 MB/s, 23 s left`.
    pub fn detail(&self) -> String {
        let (done, total) = self.control.bytes();
        let mut text = t!(
            "transfer.done_of",
            done = format::bytes(done),
            total = format::bytes(total)
        )
        .into_owned();
        if self.control.is_paused() {
            return format!("{text}, {}", t!("transfer.paused"));
        }
        if let Some(speed) = self.speed.per_second() {
            text = format!("{text}, {}/s", format::bytes(speed as u64));
            let left = total.saturating_sub(done) as f64 / speed;
            text = format!("{text}, {}", time_left(left));
        }
        text
    }
}

/// `23 s left`, `4 min left`, `2 h left`, rounded up: it never says zero.
fn time_left(seconds: f64) -> String {
    let seconds = seconds.ceil().max(1.0) as u64;
    match seconds {
        ..60 => t!("transfer.seconds_left", count = seconds),
        60..3600 => t!("transfer.minutes_left", count = seconds.div_ceil(60)),
        _ => t!("transfer.hours_left", count = seconds.div_ceil(3600)),
    }
    .into_owned()
}

/// The speed of a job, smoothed so its numbers can be read.
#[derive(Debug, Default)]
struct Speed {
    last: Option<(Instant, u64)>,
    average: Option<f64>,
}

impl Speed {
    fn sample(&mut self, now: Instant, bytes: u64) {
        if let Some((then, before)) = self.last {
            let seconds = now.duration_since(then).as_secs_f64();
            if seconds > 0.0 {
                let current = bytes.saturating_sub(before) as f64 / seconds;
                self.average = Some(match self.average {
                    Some(average) => average * 0.8 + current * 0.2,
                    None => current,
                });
            }
        }
        self.last = Some((now, bytes));
    }

    fn per_second(&self) -> Option<f64> {
        self.average.filter(|speed| *speed >= 1.0)
    }
}

/// Every job of the window, the last one first.
#[derive(Default)]
pub struct Transfers {
    pub jobs: Vec<Job>,
    next: u64,
}

impl Transfers {
    pub fn start(&mut self, work: Work, now: Instant) -> (u64, Arc<Control>) {
        let id = self.next;
        self.next += 1;
        let control = Arc::new(Control::default());
        self.jobs.insert(
            0,
            Job {
                id,
                work,
                control: control.clone(),
                progress: Progress::Running,
                started: now,
                speed: Speed::default(),
            },
        );
        (id, control)
    }

    /// Records how a job ended. A short one that went well leaves the list.
    pub fn end(&mut self, id: u64, report: Report, now: Instant) {
        let Some(index) = self.jobs.iter().position(|job| job.id == id) else {
            return;
        };
        let job = &mut self.jobs[index];
        if report.cancelled || (job.is_short(now) && report.failures.is_empty()) {
            self.jobs.remove(index);
        } else {
            job.progress = Progress::Done(report);
        }
    }

    /// Measures the speed of the ones running. Returns whether there is any.
    pub fn sample(&mut self, now: Instant) -> bool {
        let mut running = false;
        for job in self.jobs.iter_mut().filter(|job| job.is_running()) {
            running = true;
            if job.control.is_paused() {
                job.speed = Speed::default();
            } else {
                job.speed.sample(now, job.control.bytes().0);
            }
        }
        running
    }

    pub fn clear_ended(&mut self) {
        self.jobs.retain(Job::is_running);
    }

    pub fn any_running(&self) -> bool {
        self.jobs.iter().any(Job::is_running)
    }

    /// Whether the window shows that there are jobs.
    pub fn is_visible(&self, now: Instant) -> bool {
        self.jobs
            .iter()
            .any(|job| !job.is_running() || !job.is_short(now))
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn work() -> Work {
        Work::Transfer(Request {
            action: Action::Copy,
            sources: vec!["/a".into(), "/b".into()],
            destination: "/srv/photos".into(),
        })
    }

    #[test]
    fn the_title_says_what_and_where() {
        assert_eq!(work().title(false), "Copying 2 items to photos");
        assert_eq!(work().title(true), "2 items copied to photos");
        let zip = Work::Compress(vec!["/a".into()], "/srv".into(), "Trip".into());
        assert_eq!(zip.title(false), "Compressing Trip.zip");
    }

    #[test]
    fn a_short_job_is_never_seen() {
        let start = Instant::now();
        let mut transfers = Transfers::default();
        let (id, _) = transfers.start(work(), start);
        assert!(!transfers.is_visible(start + SHORT / 2));
        transfers.end(id, Report::default(), start + SHORT / 2);
        assert!(transfers.jobs.is_empty());
        let (id, _) = transfers.start(work(), start);
        assert!(transfers.is_visible(start + SHORT));
        transfers.end(id, Report::default(), start + SHORT);
        assert!(transfers.is_visible(start + SHORT));
        transfers.clear_ended();
        assert!(!transfers.is_visible(start + SHORT));
    }

    #[test]
    fn the_speed_is_smoothed() {
        let start = Instant::now();
        let mut speed = Speed::default();
        speed.sample(start, 0);
        assert_eq!(speed.per_second(), None);
        speed.sample(start + Duration::from_secs(1), 1000);
        assert_eq!(speed.per_second(), Some(1000.0));
        speed.sample(start + Duration::from_secs(2), 1000);
        assert_eq!(speed.per_second(), Some(800.0));
    }

    #[test]
    fn the_time_left_rounds_up() {
        assert_eq!(time_left(0.2), "1 s left");
        assert_eq!(time_left(61.0), "2 min left");
        assert_eq!(time_left(3601.0), "2 h left");
    }
}
