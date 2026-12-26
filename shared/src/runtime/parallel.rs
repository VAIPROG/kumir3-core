//! Bounded CPU pool for isolated integer algorithms. No pool worker can
//! submit or wait for another job through the supported language subset.
use super::tasks::{MAX_PENDING, Task};
use crate::types::{Algorithm, Expr, ParamMode, Stmt, TypeKind, Value};
use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::thread;

type Work = Box<dyn FnOnce() + Send>;
struct Pool(mpsc::SyncSender<Work>);

static WORKERS: LazyLock<Result<Pool, &'static str>> = LazyLock::new(|| {
    let count = match std::env::var("KUMIR_WORKERS") {
        Ok(s) => s
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=32).contains(n))
            .ok_or("KUMIR_WORKERS должен быть от 1 до 32")?,
        Err(_) => thread::available_parallelism()
            .map_or(1, usize::from)
            .min(32),
    };
    Pool::new(count)
});

impl Pool {
    fn new(count: usize) -> Result<Self, &'static str> {
        let (tx, rx) = mpsc::sync_channel::<Work>(MAX_PENDING);
        let rx = Arc::new(Mutex::new(rx));
        for id in 0..count {
            let rx = rx.clone();
            thread::Builder::new()
                .name(format!("kumir-cpu-{id}"))
                .stack_size(4 * 1024 * 1024)
                .spawn(move || {
                    loop {
                        // Release the receiver lock before running the algorithm.
                        let work = rx.lock().unwrap().recv();
                        match work {
                            Ok(run) => run(),
                            Err(_) => break,
                        }
                    }
                })
                .map_err(|_| "Не удалось создать рабочий поток")?;
        }
        Ok(Self(tx))
    }

    fn submit<T: Send + Sync + 'static>(
        &self,
        run: impl FnOnce() -> T + Send + 'static,
    ) -> Result<Task<T>, &'static str> {
        let (task, work) = Task::worker(run);
        self.0.try_send(work).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => "Очередь вычислений заполнена",
            mpsc::TrySendError::Disconnected(_) => "Пул вычислений остановлен",
        })?;
        Ok(task)
    }
}

pub fn submit<T: Send + Sync + 'static>(
    run: impl FnOnce() -> T + Send + 'static,
) -> Result<Task<T>, &'static str> {
    WORKERS.as_ref().map_err(|e| *e)?.submit(run)
}

// Return the result to the I/O loop without blocking a reactor thread or
// copying the response out of a multi-reader promise.
pub(crate) fn dispatch<T: Send + 'static>(
    run: impl FnOnce() -> T + Send + 'static,
) -> Result<tokio::sync::oneshot::Receiver<Result<T, String>>, &'static str> {
    let pool = WORKERS.as_ref().map_err(|e| *e)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    pool.0
        .try_send(Box::new(move || {
            if !tx.is_closed() {
                let _ = tx.send(super::tasks::capture(run));
            }
        }))
        .map_err(|_| "Очередь вычислений заполнена")?;
    Ok(rx)
}

pub fn is_intrinsic(name: &str) -> bool {
    matches!(name, "параллельно" | "parallel")
}

// Use a positive list shared by both engines. New AST forms stay isolated
// until they have an explicit rule. Branch/loop locals cannot escape.
fn local(expr: &Expr, names: &HashSet<String>) -> bool {
    match expr {
        Expr::Literal(Value::Number(n)) => n.is_integer(),
        Expr::Literal(Value::Boolean(_)) => true,
        Expr::Variable(name) => names.contains(name),
        Expr::BinaryOp(a, _, b) => local(a, names) && local(b, names),
        Expr::UnaryOp(_, a) => local(a, names),
        _ => false,
    }
}

fn block(stmts: &[Stmt], mut names: HashSet<String>) -> bool {
    stmts.iter().all(|stmt| match stmt {
        Stmt::VarDecl {
            type_kind: TypeKind::Int64,
            names: vars,
            init,
            ..
        } => {
            init.as_ref().is_none_or(|e| local(e, &names))
                && vars.iter().all(|v| names.insert(v.clone()))
        }
        Stmt::Assignment(name, e) => names.contains(name) && local(e, &names),
        Stmt::ResultAssign(e) => local(e, &names),
        Stmt::If {
            condition,
            then_branch,
            else_branch,
        } => {
            local(condition, &names)
                && block(then_branch, names.clone())
                && else_branch.as_ref().is_none_or(|b| block(b, names.clone()))
        }
        Stmt::LoopFor {
            variable,
            from,
            to,
            step,
            body,
        } => {
            let mut inner = names.clone();
            inner.insert(variable.clone());
            local(from, &names)
                && local(to, &names)
                && step.as_ref().is_none_or(|e| local(e, &names))
                && block(body, inner)
        }
        Stmt::LoopRepeat { count, body } => local(count, &names) && block(body, names.clone()),
        _ => false,
    })
}

pub const ISOLATION_ERROR: &str =
    "параллельно требует изолированный целочисленный алгоритм без ввода-вывода и вызовов";

pub fn isolated(alg: &Algorithm) -> bool {
    !alg.effects.is_async
        && alg.return_type == Some(TypeKind::Int64)
        && alg.params.iter().all(|p| {
            matches!(p.mode, ParamMode::In)
                && p.type_kind == Some(TypeKind::Int64)
                && p.default.is_none()
        })
        && alg.precondition.is_none()
        && alg.postcondition.is_none()
        && alg
            .body
            .as_ref()
            .is_some_and(|b| block(b, alg.params.iter().map(|p| p.name.to_string()).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workers_overlap_and_reuse_a_bounded_set() {
        let pool = Pool::new(2).unwrap();
        let (tx, rx) = mpsc::channel();
        let (release, hold) = mpsc::channel();
        let first = pool
            .submit(move || {
                tx.send(thread::current().id()).unwrap();
                hold.recv_timeout(std::time::Duration::from_secs(10))
                    .unwrap();
            })
            .unwrap();
        let a = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        let second = pool.submit(|| thread::current().id()).unwrap();
        let b = *second.result().unwrap().unwrap();
        release.send(()).unwrap();
        assert_ne!(a, b);
        assert_eq!(first.result(), Ok(Some(&())));
        for _ in 0..32 {
            let task = pool.submit(|| thread::current().id()).unwrap();
            assert!([a, b].contains(task.result().unwrap().unwrap()));
        }
    }
}
