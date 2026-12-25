//! KITE 3. FIFO owned by a single execution context. Pop before invoking
//! user code so nested waits can drive the same queue without holding a lock.
use std::collections::VecDeque;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU64, Ordering},
};

pub const MAX_PENDING: usize = 1024;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub struct Task<T> {
    pub id: u64,
    result: Arc<OnceLock<T>>,
}

impl<T> Task<T> {
    pub fn result(&self) -> Option<&T> {
        self.result.get()
    }
}

/// Immutable identity in Value, independent of completion. The interpreter
/// owns its error type, so only the originating engine can unpack the result.
#[derive(Clone)]
pub struct TaskHandle {
    pub id: u64,
    payload: Arc<dyn std::any::Any + Send + Sync>,
}

impl std::fmt::Debug for TaskHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Promise #{}", self.id)
    }
}

impl TaskHandle {
    pub fn new<T: Send + Sync + 'static>(task: Task<T>) -> Self {
        Self {
            id: task.id,
            payload: Arc::new(task),
        }
    }

    pub fn task<T: 'static>(&self) -> Option<&Task<T>> {
        self.payload.downcast_ref()
    }
}

// Cooperative awaits use the host stack. Bound re-entry separately from
// the number of queued jobs, including chains of bare yield statements.
thread_local! {static DEPTH:std::cell::Cell<usize>=const {std::cell::Cell::new(0)};}
struct Active;
impl Drop for Active {
    fn drop(&mut self) {
        DEPTH.set(DEPTH.get() - 1);
    }
}

type Job<C> = Box<dyn FnOnce(&mut C) + Send + Sync>;
pub struct Queue<C>(VecDeque<Job<C>>);

impl<C> Default for Queue<C> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<C> Queue<C> {
    pub fn submit<T: Send + Sync + 'static>(
        &mut self,
        run: impl FnOnce(&mut C) -> T + Send + Sync + 'static,
    ) -> Result<Task<T>, &'static str> {
        if self.0.len() >= MAX_PENDING {
            return Err("Очередь задач заполнена");
        }
        let result = Arc::new(OnceLock::new());
        let slot = result.clone();
        self.0.push_back(Box::new(move |ctx| {
            DEPTH.set(DEPTH.get() + 1);
            let _active = Active;
            let _ = slot.set(run(ctx));
        }));
        Ok(Task {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            result,
        })
    }

    pub fn pop(&mut self) -> Result<Option<Job<C>>, &'static str> {
        if self.0.is_empty() {
            return Ok(None);
        }
        if DEPTH.get() >= 16 {
            return Err("Превышена глубина ожидания задач");
        }
        Ok(self.0.pop_front())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_and_shared_completion() {
        let mut queue = Queue::<Vec<i32>>::default();
        let mut log = vec![];
        let first = queue
            .submit(|ctx| {
                ctx.push(1);
                42
            })
            .unwrap();
        let copy = first.clone();
        let second = queue.submit(|ctx| ctx.push(2)).unwrap();
        assert!(first.result().is_none());
        queue.pop().unwrap().unwrap()(&mut log);
        assert_eq!(copy.result(), Some(&42));
        assert!(second.result().is_none());
        queue.pop().unwrap().unwrap()(&mut log);
        assert_eq!(log, [1, 2]);
        assert!(queue.pop().unwrap().is_none());
    }

    #[test]
    fn backpressure_recovers_and_drop_releases_captures() {
        let mut queue = Queue::<()>::default();
        for _ in 0..MAX_PENDING {
            queue.submit(|_| ()).unwrap();
        }
        assert!(queue.submit(|_| ()).is_err());
        queue.pop().unwrap().unwrap()(&mut ());
        let token = Arc::new(());
        let weak = Arc::downgrade(&token);
        let pending = queue.submit(move |_| drop(token)).unwrap();
        drop(queue);
        assert!(weak.upgrade().is_none());
        assert!(pending.result().is_none());
    }
}
