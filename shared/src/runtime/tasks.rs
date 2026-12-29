//! KITE 3. FIFO owned by a single execution context. Pop before invoking
//! user code so nested waits can drive the same queue without holding a lock.
use std::collections::VecDeque;
use std::sync::{
    Arc, Condvar, Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};

pub const MAX_PENDING: usize = 1024;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Default)]
struct Control {
    started: Mutex<bool>,
    done: Condvar,
}

#[derive(Debug, Clone)]
pub struct Task<T> {
    pub id: u64,
    control: Option<Arc<Control>>,
    result: Arc<OnceLock<Result<T, String>>>,
}

impl<T> Task<T> {
    /// A CPU job can finish independently. Only cooperative tasks require
    /// the caller to drive the queue when no result is available.
    pub fn result(&self) -> Result<Option<&T>, &str> {
        let slot = if self.control.is_some() {
            Some(self.result.wait())
        } else {
            self.result.get()
        };
        slot.map(|value| value.as_ref().map_err(String::as_str))
            .transpose()
    }

    pub fn ready(&self) -> bool {
        self.result.get().is_some()
    }

    // Worker start and cancellation are serialized by the same mutex.
    fn cancel(&self) -> bool {
        let control = self.control.as_ref().unwrap();
        let started = control.started.lock().unwrap();
        if *started || self.result.set(Err("Задача отменена".into())).is_err() {
            return false;
        }
        control.done.notify_all();
        true
    }

    pub fn wait_for<E>(&self, ms: i64, mut pump: impl FnMut() -> Result<bool, E>) -> Result<bool, E>
    where
        E: From<&'static str>,
    {
        use std::time::{Duration, Instant};
        let duration =
            Duration::from_millis(u64::try_from(ms).map_err(|_| "Отрицательный тайм-аут")?);
        let start = Instant::now();
        if let Some(control) = &self.control {
            let guard = control.started.lock().unwrap();
            let _wait = control
                .done
                .wait_timeout_while(guard, duration, |_| !self.ready())
                .unwrap();
        } else {
            while !self.ready() && start.elapsed() < duration && pump()? {}
        }
        Ok(self.ready())
    }

    pub(super) fn worker(
        run: impl FnOnce() -> T + Send + 'static,
    ) -> (Self, Box<dyn FnOnce() + Send>)
    where
        T: Send + Sync + 'static,
    {
        let result = Arc::new(OnceLock::new());
        let slot = result.clone();
        let control = Arc::new(Control::default());
        let state = control.clone();
        let work = Box::new(move || {
            {
                let mut started = state.started.lock().unwrap();
                if slot.get().is_some() {
                    return;
                }
                *started = true;
            }
            let value = capture(run);
            let _guard = state.started.lock().unwrap();
            let _ = slot.set(value);
            state.done.notify_all();
        });
        (
            Self {
                id: NEXT.fetch_add(1, Ordering::Relaxed),
                control: Some(control),
                result,
            },
            work,
        )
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

/// Execute a fallible native block, including a task or a KITE exception handler.
pub fn capture<T>(run: impl FnOnce() -> T) -> Result<T, String> {
    DEPTH.set(DEPTH.get() + 1);
    let _active = Active;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).map_err(|payload| {
        if let Some(message) = payload.downcast_ref::<String>() {
            message.clone()
        } else {
            payload
                .downcast_ref::<&str>()
                .copied()
                .unwrap_or("Ошибка задачи")
                .to_string()
        }
    })
}

/// The native backend normally terminates on a fatal runtime error. Inside
/// a job, unwind only to its completion slot; the caller observes it at await.
pub fn fail(message: String) -> ! {
    if DEPTH.get() > 0 {
        std::panic::resume_unwind(Box::new(message));
    }
    eprintln!("{message}");
    std::process::exit(1)
}

type Job<C> = Box<dyn FnOnce(&mut C) + Send + Sync>;
pub struct Queue<C> {
    jobs: VecDeque<(u64, Job<C>)>,
    pub channels: super::mailbox::Channels,
}

impl<C> Default for Queue<C> {
    fn default() -> Self {
        Self {
            jobs: VecDeque::new(),
            channels: Default::default(),
        }
    }
}

impl<C> Queue<C> {
    pub fn submit<T: Send + Sync + 'static>(
        &mut self,
        run: impl FnOnce(&mut C) -> T + Send + Sync + 'static,
    ) -> Result<Task<T>, &'static str> {
        if self.jobs.len() >= MAX_PENDING {
            return Err("Очередь задач заполнена");
        }
        let result = Arc::new(OnceLock::new());
        let slot = result.clone();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        self.jobs.push_back((
            id,
            Box::new(move |ctx| {
                let _ = slot.set(capture(|| run(ctx)));
            }),
        ));
        Ok(Task {
            control: None,
            id,
            result,
        })
    }

    pub fn cancel<T>(&mut self, task: &Task<T>) -> bool {
        if task.control.is_some() {
            return task.cancel();
        }
        if let Some(index) = self.jobs.iter().position(|(id, _)| *id == task.id) {
            self.jobs.remove(index);
            return task.result.set(Err("Задача отменена".into())).is_ok();
        }
        false
    }

    pub fn pop(&mut self) -> Result<Option<Job<C>>, &'static str> {
        if self.jobs.is_empty() {
            return Ok(None);
        }
        if DEPTH.get() >= 16 {
            return Err("Превышена глубина ожидания задач");
        }
        Ok(self.jobs.pop_front().map(|(_, job)| job))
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
        assert!(first.result().unwrap().is_none());
        queue.pop().unwrap().unwrap()(&mut log);
        assert_eq!(copy.result().unwrap(), Some(&42));
        assert!(second.result().unwrap().is_none());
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
        assert!(pending.result().unwrap().is_none());
    }

    #[test]
    fn cancel_before_start_and_poll() {
        let mut queue = Queue::<()>::default();
        let task = queue.submit(|_| 7).unwrap();
        assert_eq!(task.wait_for::<&str>(0, || unreachable!()), Ok(false));
        assert!(queue.cancel(&task));
        assert!(queue.pop().unwrap().is_none());
        assert!(!queue.cancel(&task));
        assert!(task.result().is_err());
        let (task, run) = Task::<i32>::worker(|| 42);
        assert!(queue.cancel(&task));
        run();
        assert_eq!(task.result(), Err("Задача отменена"));
    }

    #[test]
    fn running_worker_survives_timeout() {
        let (started, ready) = std::sync::mpsc::channel();
        let (release, gate) = std::sync::mpsc::channel();
        let (task, run) = Task::worker(move || {
            started.send(()).unwrap();
            gate.recv().unwrap()
        });
        let handle = std::thread::spawn(run);
        ready.recv().unwrap();
        assert!(!Queue::<()>::default().cancel(&task));
        assert_eq!(task.wait_for::<&str>(1, || unreachable!()), Ok(false));
        release.send(42).unwrap();
        handle.join().unwrap();
        assert_eq!(task.result(), Ok(Some(&42)));
    }
}
