//! A bounded HTTP ingress loop. Only owned request fields and sockets cross
//! the thread boundary. User algorithms still run on the calling thread.
use super::server::{Frame, Request};
use std::{
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};
use tokio::{
    io::AsyncReadExt,
    sync::{OwnedSemaphorePermit, Semaphore, oneshot},
    time::timeout,
};

struct Ready {
    stream: Result<TcpStream, String>,
    request: Request,
    // Bound both in-flight reads and completed requests waiting for Kumir.
    _slot: OwnedSemaphorePermit,
}

struct Worker {
    stop: oneshot::Sender<()>,
    thread: thread::JoinHandle<()>,
}

pub(super) struct Server {
    pub address: SocketAddr,
    ready: Mutex<mpsc::Receiver<Result<Ready, String>>>,
    worker: Mutex<Option<Worker>>,
}

impl Server {
    pub fn bind(address: &str, limit: i64) -> Result<Self, String> {
        if !(1..=128).contains(&limit) {
            return Err("Лимит HTTP-сервера должен быть от 1 до 128".into());
        }
        let listener = TcpListener::bind(address).map_err(|e| e.to_string())?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .map_err(|e| e.to_string())?;
        // One additional entry for a terminal accept error. Never block the reactor.
        let (tx, rx) = mpsc::sync_channel(limit as usize + 1);
        let (stop, shutdown) = oneshot::channel();
        let thread = thread::Builder::new()
            .name("kumir-http".into())
            .spawn(move || {
                runtime.block_on(async move {
                    tokio::select! {
                        _ = shutdown => {},
                        result = serve(listener, limit as usize, tx.clone()) => {
                            if let Err(e) = result {
                                let _ = tx.try_send(Err(e.to_string()));
                            }
                        }
                    }
                });
                // Dropping this private runtime cancels all outstanding reads.
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            address,
            ready: Mutex::new(rx),
            worker: Mutex::new(Some(Worker { stop, thread })),
        })
    }

    pub fn next(&self) -> Result<(TcpStream, Request), String> {
        let ready = self
            .ready
            .lock()
            .map_err(|_| "Очередь HTTP недоступна")?
            .recv()
            .map_err(|_| "HTTP-сервер закрыт")??;
        let stream = ready.stream?;
        stream.set_nonblocking(false).map_err(|e| e.to_string())?;
        Ok((stream, ready.request))
    }

    pub fn stop(&self) {
        if let Some(worker) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = worker.stop.send(());
            let _ = worker.thread.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

async fn serve(
    listener: TcpListener,
    limit: usize,
    tx: mpsc::SyncSender<Result<Ready, String>>,
) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let slots = Arc::new(Semaphore::new(limit));
    loop {
        let slot = slots
            .clone()
            .acquire_owned()
            .await
            .expect("private semaphore");
        let (mut stream, _) = listener.accept().await?;
        let tx = tx.clone();
        tokio::spawn(async move {
            let request = timeout(Duration::from_secs(10), read(&mut stream))
                .await
                .unwrap_or(Err(408));
            let ready = Ready {
                stream: stream.into_std().map_err(|e| e.to_string()),
                request,
                _slot: slot,
            };
            let _ = tx.try_send(Ok(ready));
        });
    }
}

async fn read(stream: &mut tokio::net::TcpStream) -> Request {
    let mut frame = Frame::default();
    let mut buf = [0; 4096];
    loop {
        let n = stream.read(&mut buf).await.map_err(|_| 408u16)?;
        if n == 0 {
            return Err(400);
        }
        if let Some(request) = frame.feed(&buf[..n])? {
            return Ok(request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reject_unbounded_capacity() {
        for limit in [-1, 0, 129, i64::MAX] {
            assert!(Server::bind("127.0.0.1:0", limit).is_err());
        }
    }

    #[test]
    fn shutdown_wakes_waiter_and_releases_listener() {
        let server = Arc::new(Server::bind("127.0.0.1:0", 2).unwrap());
        let mut slow = TcpStream::connect(server.address).unwrap();
        slow.write_all(b"GET /slow HTTP/1.1\r\n").unwrap();
        let mut fast = TcpStream::connect(server.address).unwrap();
        fast.write_all(b"GET /fast HTTP/1.0\r\n\r\n").unwrap();
        let ready = server
            .ready
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(4))
            .unwrap()
            .unwrap();
        assert_eq!(ready.request.unwrap()[1], "/fast");
        drop(ready.stream);
        let waiting = server.clone();
        let waiter = thread::spawn(move || waiting.next());
        server.stop();
        assert!(waiter.join().unwrap().is_err());
        server.stop();
        assert!(TcpStream::connect_timeout(&server.address, Duration::from_secs(1)).is_err());
    }

    #[test]
    fn completed_request_keeps_slot_until_consumed() {
        let server = Server::bind("127.0.0.1:0", 1).unwrap();
        let mut first = TcpStream::connect(server.address).unwrap();
        first.write_all(b"GET /one HTTP/1.0\r\n\r\n").unwrap();
        let queue = server.ready.lock().unwrap();
        let one = queue.recv_timeout(Duration::from_secs(4)).unwrap().unwrap();
        assert_eq!(one.request.as_ref().unwrap()[1], "/one");
        let mut second = TcpStream::connect(server.address).unwrap();
        second.write_all(b"GET /two HTTP/1.0\r\n\r\n").unwrap();
        assert!(matches!(
            queue.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        drop(one);
        let two = queue.recv_timeout(Duration::from_secs(4)).unwrap().unwrap();
        assert_eq!(two.request.unwrap()[1], "/two");
    }
}
