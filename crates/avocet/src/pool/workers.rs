//! A persistent pool of threads for the frame threads (design 20): jobs run in the order
//! they are queued, each on whichever thread is free. Threads start with the pool and stop
//! when it is dropped, so no picture pays for spawning them.
//!
//! A job may wait for a job queued before it (a picture for the rows of its reference, a
//! cost for the half-resolution picture before it), never for one queued after it. Since
//! threads take jobs in queue order, every job queued before a running one has started, so
//! these waits cannot deadlock however few threads there are.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

type Job = Box<dyn FnOnce() + Send + 'static>;

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    closing: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}

pub(crate) struct Workers {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl std::fmt::Debug for Workers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Workers").field("threads", &self.threads.len()).finish()
    }
}

impl Workers {
    pub(crate) fn new(threads: usize) -> Workers {
        assert!(threads > 0, "a pool has a thread");
        let shared = Arc::new(Shared::default());
        let threads = (0..threads)
            .map(|i| {
                let shared = Arc::clone(&shared);
                std::thread::Builder::new()
                    .name(format!("avocet-{i}"))
                    .spawn(move || run(&shared))
                    .expect("spawn a worker thread")
            })
            .collect();
        Workers { shared, threads }
    }

    /// Queues `job` behind every job queued before it.
    pub(crate) fn spawn(&self, job: impl FnOnce() + Send + 'static) {
        self.spawner().spawn(job);
    }

    /// A handle that queues jobs from inside other jobs.
    pub(crate) fn spawner(&self) -> Spawner {
        Spawner(Arc::clone(&self.shared))
    }
}

/// Queues jobs on a pool. A job queued by another job may wait only for jobs that have
/// started already (the rule above).
#[derive(Clone)]
pub(crate) struct Spawner(Arc<Shared>);

impl Spawner {
    pub(crate) fn spawn(&self, job: impl FnOnce() + Send + 'static) {
        let mut q = self.0.queue.lock().expect("job queue");
        q.jobs.push_back(Box::new(job));
        drop(q);
        self.0.ready.notify_one();
    }
}

/// A worker: takes jobs in order until the pool closes. A job that panics has already told
/// whoever waits for it (its result channel and progress close as it unwinds), so the
/// thread carries on with the next one.
fn run(shared: &Shared) {
    loop {
        let job = {
            let mut q = shared.queue.lock().expect("job queue");
            loop {
                if let Some(job) = q.jobs.pop_front() {
                    break job;
                }
                if q.closing {
                    return;
                }
                let _idle = crate::waits::enter(crate::waits::State::Idle);
                q = shared.ready.wait(q).expect("job queue");
            }
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
    }
}

/// Runs the jobs still queued, then stops and joins every thread.
impl Drop for Workers {
    fn drop(&mut self) {
        self.shared.queue.lock().expect("job queue").closing = true;
        self.shared.ready.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
