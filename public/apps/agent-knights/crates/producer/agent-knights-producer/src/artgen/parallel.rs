//! Order-preserving worker pool for model image requests.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use anyhow::Result;

// Kept small and order-preserving so cache/caller mapping stays deterministic.
pub fn parallel_map<T, R, F>(jobs: Vec<T>, max_parallel: usize, process: F) -> Result<Vec<R>>
where
    T: Send,
    R: Send,
    F: Fn(&T) -> Result<R> + Sync,
{
    if jobs.is_empty() {
        return Ok(Vec::new());
    }
    let workers = max_parallel.max(1).min(jobs.len());
    let queue = Mutex::new(jobs.into_iter().enumerate().collect::<Vec<_>>());
    let results: Mutex<Vec<(usize, Result<R>)>> = Mutex::new(Vec::new());
    let failed = AtomicBool::new(false);

    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    if failed.load(Ordering::Relaxed) {
                        break;
                    }
                    let job = queue.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).pop();
                    let Some((index, job)) = job else {
                        break;
                    };
                    let result = process(&job);
                    if result.is_err() {
                        failed.store(true, Ordering::Relaxed);
                    }
                    results
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push((index, result));
                }
            });
        }
    });

    let mut collected = results.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner());
    collected.sort_by_key(|(index, _)| *index);
    collected.into_iter().map(|(_, result)| result).collect()
}
