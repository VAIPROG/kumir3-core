//! A bounded HTTP ingress loop. Only owned request fields and sockets cross
//! the thread boundary. Decorated routes run in the bounded worker pool.
use super::server::{Frame, Request};
use std::{
    collections::HashMap,
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex, RwLock, mpsc},
    thread,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{OwnedSemaphorePermit, Semaphore, oneshot, watch},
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

type Routes = Arc<RwLock<HashMap<String, Arc<[u8]>>>>;

pub(super) struct Server {
    routes: Routes,
    pub address: SocketAddr,
    ready: Mutex<mpsc::Receiver<Result<Ready, String>>>,
    worker: Mutex<Option<Worker>>,
}

impl Server {
    pub fn bind(address: &str, limit: i64) -> Result<Self, String> {
        if !(1..=256).contains(&limit) {
            return Err("Лимит HTTP-сервера должен быть от 1 до 256".into());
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
        let routes = Routes::default();
        let registered = routes.clone();
        let thread = thread::Builder::new()
            .name("kumir-http".into())
            .spawn(move || {
                runtime.block_on(async move {
                    tokio::select! {
                        _ = shutdown => {},
                        result = serve(listener, limit as usize, Delivery::Queue(tx.clone(),registered)) => {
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
            routes,
            address,
            ready: Mutex::new(rx),
            worker: Mutex::new(Some(Worker { stop, thread })),
        })
    }

    // Exact public GET targets only. Keep one pre-encoded response per route,
    // bounded separately from the per-connection request buffers.
    pub fn register(&self, path: &str, mime: &str, body: &str) -> Result<(), String> {
        if !path.starts_with('/')
            || path.len() > 2048
            || !path
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'?' | b'#'))
        {
            return Err("Нужен HTTP-путь без параметров и фрагмента".into());
        }
        if mime.len() > 256 || !super::server::valid_mime(mime) || body.len() > 65536 {
            return Err("Неверный тип или размер статического ответа".into());
        }
        let mut routes = self
            .routes
            .write()
            .map_err(|_| "Таблица маршрутов недоступна")?;
        if routes.len() >= 64 && !routes.contains_key(path) {
            return Err("Допускается до 64 статических маршрутов".into());
        }
        let response = format!(
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        routes.insert(path.to_owned(), Arc::from(response.into_bytes()));
        Ok(())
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

enum Delivery {
    Queue(mpsc::SyncSender<Result<Ready, String>>, Routes),
    Router(Arc<super::web::Router>),
}

pub(super) fn run_router(
    address: &str,
    limit: i64,
    router: super::web::Router,
) -> Result<(), String> {
    if !(1..=256).contains(&limit) {
        return Err("Лимит HTTP-сервера должен быть от 1 до 256".into());
    }
    let listener = TcpListener::bind(address).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(serve(
        listener,
        limit as usize,
        Delivery::Router(Arc::new(router)),
    ))
    .map_err(|e| e.to_string())
}

async fn serve(listener: TcpListener, limit: usize, delivery: Delivery) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let slots = Arc::new(Semaphore::new(limit));
    let (tx, routes) = match delivery {
        Delivery::Queue(tx, routes) => (tx, routes),
        Delivery::Router(router) => return serve_router(listener, slots, router).await,
    };
    loop {
        let tx = tx.clone();
        let routes = routes.clone();
        let slot = slots
            .clone()
            .acquire_owned()
            .await
            .expect("private semaphore");
        let (mut stream, _) = listener.accept().await?;
        tokio::spawn(async move {
            let request = timeout(
                Duration::from_secs(10),
                read(&mut stream, &mut Frame::default(), &[]),
            )
            .await
            .unwrap_or(Err(408));
            if let Ok([method, target, _]) = &request
                && method == "GET"
            {
                // Drop the read guard before any socket operation. Keep the
                // semaphore slot until completion, timeout or server shutdown.
                let reply = routes.read().ok().and_then(|map| map.get(target).cloned());
                if let Some(bytes) = reply {
                    let _ = timeout(Duration::from_secs(10), stream.write_all(&bytes)).await;
                    return;
                }
            }
            let ready = Ready {
                stream: stream.into_std().map_err(|e| e.to_string()),
                request,
                _slot: slot,
            };
            let _ = tx.try_send(Ok(ready));
        });
    }
}

// Keep at most one accepted socket waiting for admission, without reading
// it or spawning a waiting task. The low-level queue keeps its original limit.
async fn serve_router(
    listener: tokio::net::TcpListener,
    slots: Arc<Semaphore>,
    router: Arc<super::web::Router>,
) -> std::io::Result<()> {
    let pressure = watch::Sender::new(false);
    loop {
        let (mut stream, _) = listener.accept().await?;
        let slot = match slots.clone().try_acquire_owned() {
            Ok(slot) => slot,
            Err(_) => {
                pressure.send_replace(true);
                let slot = slots
                    .clone()
                    .acquire_owned()
                    .await
                    .expect("private semaphore");
                pressure.send_replace(false);
                slot
            }
        };
        let router = router.clone();
        let pressure = pressure.clone();
        tokio::spawn(async move {
            serve_connection(&mut stream, &router, &pressure).await;
            drop(slot);
        });
    }
}

const MAX_REQUESTS: usize = 100;

// A waiter can arrive while all handlers are busy. The next idle socket
// must see that demand too. Claim it once, even if several readers wake.
async fn yield_idle(pressure: &watch::Sender<bool>) {
    let mut changes = pressure.subscribe();
    loop {
        if changes.wait_for(|waiting| *waiting).await.is_err() {
            return;
        }
        if pressure.send_replace(false) {
            return;
        }
    }
}

async fn serve_connection(
    stream: &mut tokio::net::TcpStream,
    router: &super::web::Router,
    pressure: &watch::Sender<bool>,
) {
    let mut tail = Vec::new();
    let mut frame = Frame::default();
    let _ = stream.set_nodelay(true);
    for index in 0..MAX_REQUESTS {
        // Read the next chunk directly instead of peeking and reading it twice.
        // A clean idle EOF does not warrant a 408 after the previous response.
        let mut buf = [0; 4096];
        let pending = if index != 0 && tail.is_empty() {
            tokio::select! {
                biased;
                result = timeout(Duration::from_secs(5), stream.read(&mut buf)) => match result {
                    Ok(Ok(n)) if n > 0 => &buf[..n],
                    _ => return,
                },
                _ = yield_idle(pressure) => return,
            }
        } else {
            tail.as_slice()
        };
        frame.headers = Some(Vec::new());
        let request = timeout(Duration::from_secs(10), read(stream, &mut frame, pending))
            .await
            .unwrap_or(Err(408));
        let keep = request.is_ok() && frame.persistent && index + 1 < MAX_REQUESTS;
        let headers = frame.headers.take().unwrap_or_default();
        if !router.respond(stream, request, headers, keep).await || !keep {
            return;
        }
        tail = frame.take_tail();
    }
}

async fn read(stream: &mut tokio::net::TcpStream, frame: &mut Frame, pending: &[u8]) -> Request {
    if !pending.is_empty()
        && let Some(request) = frame.feed(pending)?
    {
        return Ok(request);
    }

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

    const GET: &[u8] = b"GET / HTTP/1.1\r\nHost: test\r\n\r\n";

    fn start_router(limit: usize) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(serve(listener, limit, Delivery::Router(Arc::default())));
        addr
    }

    // An empty router replies 404 with no body, without using the CPU pool.
    async fn response(client: &mut tokio::net::TcpStream) {
        timeout(Duration::from_secs(3), async {
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                header.push(client.read_u8().await.unwrap());
            }
            assert!(header.starts_with(b"HTTP/1.1 404 "));
        })
        .await
        .expect("new client blocked behind idle keep-alive");
    }

    #[tokio::test]
    async fn only_one_idle_connection_yields_per_waiter() {
        let addr = start_router(2);
        let mut a = tokio::net::TcpStream::connect(addr).await.unwrap();
        let mut b = tokio::net::TcpStream::connect(addr).await.unwrap();
        for client in [&mut a, &mut b] {
            client.write_all(GET).await.unwrap();
            response(client).await;
        }
        let mut c = tokio::net::TcpStream::connect(addr).await.unwrap();
        c.write_all(GET).await.unwrap();
        response(&mut c).await;
        let survivor = timeout(Duration::from_secs(2), async {
            tokio::select! {
                r = a.read_u8() => { assert!(r.is_err()); &mut b },
                r = b.read_u8() => { assert!(r.is_err()); &mut a },
            }
        })
        .await
        .unwrap();
        for client in [survivor, &mut c] {
            client.write_all(GET).await.unwrap();
            response(client).await;
        }
    }

    #[tokio::test]
    async fn pending_admission_preserves_partial_pipelined_request() {
        let addr = start_router(1);
        let mut a = tokio::net::TcpStream::connect(addr).await.unwrap();
        a.write_all(&[GET, &GET[..8]].concat()).await.unwrap();
        response(&mut a).await;
        let mut b = tokio::net::TcpStream::connect(addr).await.unwrap();
        b.write_all(GET).await.unwrap();
        assert!(
            timeout(Duration::from_millis(50), b.read_u8())
                .await
                .is_err()
        );
        a.write_all(&GET[8..]).await.unwrap();
        response(&mut a).await;
        response(&mut b).await;
    }

    #[test]
    fn public_get_is_served_without_driving_the_application_queue() {
        let server = Server::bind("127.0.0.1:0", 2).unwrap();
        let fetch = |target: &str| {
            let mut client = TcpStream::connect(server.address).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            write!(client, "{target} HTTP/1.1\r\nHost: test\r\n\r\n").unwrap();
            client
        };
        for body in ["ёж", "updated"] {
            server.register("/ping", "text/plain", body).unwrap();
            let mut response = String::new();
            std::io::Read::read_to_string(&mut fetch("GET /ping"), &mut response).unwrap();
            assert!(response.ends_with(&format!("Content-Length: {}\r\n\r\n{body}", body.len())));
        }
        for target in ["POST /ping", "GET /ping?q", "GET /ping/"] {
            let _client = fetch(target);
            let item = server
                .ready
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(4))
                .unwrap()
                .unwrap();
            let [method, path, _] = item.request.unwrap();
            assert_eq!(format!("{method} {path}"), target);
        }
    }

    #[test]
    fn static_routes_bound_storage_and_reject_header_injection() {
        let server = Server::bind("127.0.0.1:0", 256).unwrap();
        assert!(server.register("/", "text/plain\r\nX: unsafe", "").is_err());
        assert!(
            server
                .register("/", "text/plain", &"x".repeat(65537))
                .is_err()
        );
        for path in ["", "relative", "/a b", "/a?x", "/a#b"] {
            assert!(server.register(path, "text/plain", "").is_err());
        }
        for i in 0..64 {
            server.register(&format!("/{i}"), "text/plain", "").unwrap();
        }
        assert!(server.register("/extra", "text/plain", "").is_err());
        server.register("/0", "text/plain", "updated").unwrap();
    }

    #[test]
    fn reject_unbounded_capacity() {
        for limit in [-1, 0, 257, i64::MAX] {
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
