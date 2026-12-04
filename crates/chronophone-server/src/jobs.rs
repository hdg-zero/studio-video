//! Job queue of the web UI (`ui/jobs.ts`). Jobs run one at a time: a render already uses every
//! core, and running steps of the same project concurrently would race on its files.

use chronophone_core::log::{self, Event};
use chronophone_protocol::{ActionKind, ActionOptions, JobInfo, JobState, LogLine, ServerEvent};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio_util::sync::CancellationToken;

/// Finished jobs kept.
const KEEP_JOBS: usize = 50;
/// Log lines kept.
const KEEP_LOGS: usize = 2000;

/// Receives every job update and log line.
pub type Emit = Arc<dyn Fn(ServerEvent) + Send + Sync>;
/// Maps a project name to its folder.
pub type Resolve = Arc<dyn Fn(&str) -> Result<PathBuf, String> + Send + Sync>;

/// `Date.now()`.
pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64)
}

#[derive(Default)]
struct State {
    jobs: Vec<JobInfo>,
    logs: VecDeque<LogLine>,
    current: Option<(String, CancellationToken)>,
}

impl State {
    fn job(&mut self, id: &str) -> Option<&mut JobInfo> {
        self.jobs.iter_mut().find(|j| j.id == id)
    }
}

struct Inner {
    state: Mutex<State>,
    emit: Emit,
    resolve: Resolve,
}

impl Inner {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("job queue lock")
    }

    fn publish(&self, job: JobInfo) {
        (self.emit)(ServerEvent::Job { job });
    }

    /// A log message or progress update, from any thread. Never logs itself.
    fn on_event(&self, e: &Event) {
        let event = {
            let mut s = self.lock();
            let job_id = s.current.as_ref().map(|c| c.0.clone());
            match e {
                Event::Log { level, msg, time } => {
                    let line = LogLine { job_id, level: *level, msg: msg.clone(), time: *time };
                    s.logs.push_back(line.clone());
                    while s.logs.len() > KEEP_LOGS {
                        s.logs.pop_front();
                    }
                    ServerEvent::Log(line)
                }
                Event::Progress { progress, .. } => {
                    let Some(id) = job_id else { return };
                    let Some(job) = s.job(&id) else { return };
                    job.progress = Some(progress.clone());
                    ServerEvent::Job { job: job.clone() }
                }
            }
        };
        (self.emit)(event);
    }

    /// Marks the next queued job running; `None` when there is none.
    fn start_next(&self) -> Option<(JobInfo, CancellationToken)> {
        let mut s = self.lock();
        if s.current.is_some() {
            return None;
        }
        let job = s.jobs.iter_mut().find(|j| j.state == JobState::Queued)?;
        job.state = JobState::Running;
        job.started = Some(now_ms());
        let job = job.clone();
        let token = CancellationToken::new();
        s.current = Some((job.id.clone(), token.clone()));
        Some((job, token))
    }

    async fn run(
        &self,
        job: &JobInfo,
        cancel: &CancellationToken,
    ) -> chronophone_core::Result<chronophone_protocol::ActionResult> {
        let dir = (self.resolve)(&job.project).map_err(chronophone_core::Error::Msg)?;
        let project = chronophone_core::project::load_project(&chronophone_core::js::path::text(&dir))?;
        chronophone_pipeline::run_action(project, job.kind, &job.options, cancel).await
    }

    /// Starts the next queued job unless one is running, as the TypeScript queue does at once
    /// on submission (the answer already shows the job running).
    fn kick(self: &Arc<Self>) {
        if let Some((job, cancel)) = self.start_next() {
            self.announce(&job);
            tokio::spawn(Arc::clone(self).chain(job, cancel));
        }
    }

    fn announce(&self, job: &JobInfo) {
        self.publish(job.clone());
        log::step(&format!("{} {}", job.kind.name(), job.project));
    }

    /// Runs `job`, then the jobs queued meanwhile.
    async fn chain(self: Arc<Self>, mut job: JobInfo, mut cancel: CancellationToken) {
        loop {
            self.finish(&job, &cancel).await;
            match self.start_next() {
                Some((next, token)) => {
                    self.announce(&next);
                    (job, cancel) = (next, token);
                }
                None => return,
            }
        }
    }

    async fn finish(&self, job: &JobInfo, cancel: &CancellationToken) {
        let outcome = self.run(job, cancel).await;
        let (state, result, error) = match outcome {
            Ok(result) => (JobState::Done, Some(result), None),
            Err(e) if cancel.is_cancelled() || e.is_abort() => {
                log::warn(&format!("{} {} : annulé", job.kind.name(), job.project));
                (JobState::Cancelled, None, None)
            }
            Err(e) => {
                let message = e.to_string();
                log::error(&message);
                (JobState::Failed, None, Some(message))
            }
        };
        let finished = {
            let mut s = self.lock();
            s.current = None;
            s.job(&job.id).map(|j| {
                j.state = state;
                j.result = result;
                j.error = error;
                j.ended = Some(now_ms());
                j.clone()
            })
        };
        if let Some(j) = finished {
            self.publish(j);
        }
        (self.emit)(ServerEvent::Project { name: job.project.clone() });
    }
}

/// The queue: submit, cancel, list, and the recent log.
pub struct JobQueue {
    inner: Arc<Inner>,
    listener: u64,
}

impl JobQueue {
    /// A queue publishing through `emit`; jobs run on the current Tokio runtime.
    pub fn new(emit: Emit, resolve: Resolve) -> Self {
        let inner = Arc::new(Inner { state: Mutex::new(State::default()), emit, resolve });
        let weak: Weak<Inner> = Arc::downgrade(&inner);
        let listener = log::on_event(move |e| {
            if let Some(inner) = weak.upgrade() {
                inner.on_event(e);
            }
        });
        Self { inner, listener }
    }

    /// Jobs kept, oldest first.
    pub fn list(&self) -> Vec<JobInfo> {
        self.inner.lock().jobs.clone()
    }

    /// The last `n` log lines.
    pub fn logs(&self, n: usize) -> Vec<LogLine> {
        let s = self.inner.lock();
        s.logs.iter().skip(s.logs.len().saturating_sub(n)).cloned().collect()
    }

    /// Queues a step; it starts when the jobs before it are done.
    pub fn submit(&self, project: &str, kind: ActionKind, options: ActionOptions) -> JobInfo {
        let job = JobInfo {
            id: uuid::Uuid::new_v4().to_string(),
            project: project.to_owned(),
            kind,
            options,
            state: JobState::Queued,
            created: now_ms(),
            started: None,
            ended: None,
            progress: None,
            result: None,
            error: None,
        };
        {
            let mut s = self.inner.lock();
            s.jobs.push(job.clone());
            let finished: Vec<String> = s.jobs.iter().filter(|j| j.ended.is_some()).map(|j| j.id.clone()).collect();
            let excess = finished.len().saturating_sub(KEEP_JOBS);
            s.jobs.retain(|j| !finished[..excess].contains(&j.id));
        }
        self.inner.publish(job.clone());
        self.inner.kick();
        let mut s = self.inner.lock();
        s.job(&job.id).map_or(job, |j| j.clone())
    }

    /// Cancels a queued job, or stops the running one (finished work stays cached); false when
    /// there is no such job.
    pub fn cancel(&self, id: &str) -> bool {
        let update = {
            let mut s = self.inner.lock();
            let running = s.current.as_ref().filter(|c| c.0 == id).map(|c| c.1.clone());
            let Some(job) = s.job(id) else { return false };
            if job.state == JobState::Queued {
                job.state = JobState::Cancelled;
                job.ended = Some(now_ms());
                Some(job.clone())
            } else {
                if let Some(token) = running {
                    token.cancel();
                }
                None
            }
        };
        if let Some(job) = update {
            self.inner.publish(job);
        }
        true
    }

    /// Whether a job of `project` is queued or running.
    pub fn busy(&self, project: &str) -> bool {
        self.inner.lock().jobs.iter().any(|j| j.project == project && j.state.is_active())
    }

    /// Stops everything (server shutdown): cancels the queued jobs, stops the running one and
    /// waits for it.
    pub async fn close(&self) {
        let queued: Vec<String> =
            self.inner.lock().jobs.iter().filter(|j| j.state == JobState::Queued).map(|j| j.id.clone()).collect();
        for id in queued {
            self.cancel(&id);
        }
        let running = self.inner.lock().current.as_ref().map(|c| c.1.clone());
        if let Some(token) = running {
            token.cancel();
            while self.inner.lock().current.is_some() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

impl Drop for JobQueue {
    fn drop(&mut self) {
        log::off_event(self.listener);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(root: PathBuf) -> (JobQueue, Arc<Mutex<Vec<ServerEvent>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let emit: Emit = Arc::new(move |e| sink.lock().unwrap().push(e));
        let resolve: Resolve = Arc::new(move |name| Ok(root.join(name)));
        (JobQueue::new(emit, resolve), seen)
    }

    async fn settle(q: &JobQueue) {
        for _ in 0..200 {
            if q.list().iter().all(|j| !j.state.is_active()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("jobs still running");
    }

    #[tokio::test]
    async fn jobs_run_in_order_and_report_failures() {
        let dir = tempfile::tempdir().unwrap();
        let (q, seen) = queue(dir.path().to_path_buf());
        let a = q.submit("absent", ActionKind::Timeline, ActionOptions::default());
        let b = q.submit("absent", ActionKind::Timeline, ActionOptions::default());
        assert!(q.busy("absent"));
        settle(&q).await;
        let jobs = q.list();
        assert_eq!(jobs.iter().map(|j| j.state).collect::<Vec<_>>(), [JobState::Failed, JobState::Failed]);
        assert!(jobs[0].error.as_deref().unwrap().contains("no capsule.json"), "{:?}", jobs[0].error);
        assert!(jobs[0].ended.unwrap() <= jobs[1].started.unwrap());
        // the error was logged while the job ran: the line names it
        let logs = q.logs(500);
        assert!(logs.iter().any(|l| l.job_id.as_deref() == Some(a.id.as_str()) && l.msg.contains("no capsule.json")));
        let events = seen.lock().unwrap();
        assert!(events.iter().any(|e| matches!(e, ServerEvent::Project { name } if name == "absent")));
        assert!(!q.cancel("nope"));
        assert!(q.cancel(&b.id), "a finished job can still be named");
    }

    #[tokio::test]
    async fn queued_jobs_can_be_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let (q, _) = queue(dir.path().to_path_buf());
        let jobs: Vec<JobInfo> =
            (0..3).map(|_| q.submit("absent", ActionKind::Timeline, ActionOptions::default())).collect();
        q.cancel(&jobs[2].id);
        settle(&q).await;
        assert_eq!(q.list()[2].state, JobState::Cancelled);
        q.close().await;
    }
}
