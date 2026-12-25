//! Socket handles belong to one library instance. Never hold the handle table
//! lock while waiting for a peer.
use crate::types::{
    TypeKind, Value,
    library::{LibFunctionDef, LibParamDef, NativeResult},
};
use std::{
    collections::HashMap,
    io::{ErrorKind, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HANDLES: usize = 256;

pub(super) fn connect(address: &str) -> Result<TcpStream, String> {
    let mut last = "Адрес не найден".to_string();
    let start = Instant::now();
    for addr in address.to_socket_addrs().map_err(|e| e.to_string())? {
        let Some(remaining) = TIMEOUT.checked_sub(start.elapsed()) else {
            break;
        };
        match TcpStream::connect_timeout(&addr, remaining) {
            Ok(stream) => return configure(stream),
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("Не удалось подключиться к {address}: {last}"))
}

fn configure(stream: TcpStream) -> Result<TcpStream, String> {
    stream
        .set_read_timeout(Some(TIMEOUT))
        .and_then(|_| stream.set_write_timeout(Some(TIMEOUT)))
        .map_err(|e| e.to_string())?;
    Ok(stream)
}

pub(super) fn accept(listener: &TcpListener) -> Result<TcpStream, String> {
    accept_with_limit(listener, Some(TIMEOUT))
}

fn accept_with_limit(listener: &TcpListener, limit: Option<Duration>) -> Result<TcpStream, String> {
    listener
        .set_nonblocking(limit.is_some())
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).map_err(|e| e.to_string())?;
                return configure(stream);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if limit.is_some_and(|deadline| start.elapsed() >= deadline) {
                    return Err("Истекло время ожидания TCP".into());
                }
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

enum Socket {
    HttpServer(super::concurrent::Server),
    HttpRequest(TcpStream, Mutex<Option<super::server::Request>>),
    Stream(TcpStream),
    Listener(TcpListener),
    Datagram(UdpSocket, Mutex<Option<SocketAddr>>),
}

#[derive(Default)]
struct Handles {
    next: i64,
    sockets: HashMap<i64, Arc<Socket>>,
}

#[derive(Default)]
struct Sockets(Mutex<Handles>);
impl Sockets {
    fn insert(&self, socket: Socket) -> NativeResult {
        let mut table = self.0.lock().map_err(|_| "Таблица сокетов недоступна")?;
        if table.sockets.len() >= MAX_HANDLES {
            return Err("Превышен лимит открытых сокетов".into());
        }
        let id = table
            .next
            .checked_add(1)
            .ok_or("Нет свободных номеров сокетов")?;
        table.next = id;
        table.sockets.insert(id, Arc::new(socket));
        Ok(id.into())
    }
    fn get(&self, id: i64) -> Result<Arc<Socket>, String> {
        self.0
            .lock()
            .map_err(|_| "Таблица сокетов недоступна")?
            .sockets
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("Нет открытого сокета {id}"))
    }
}
fn text(args: &[Value], i: usize) -> Result<&str, String> {
    match args.get(i) {
        Some(Value::String(s)) => Ok(s),
        _ => Err(format!("Ожидается строка в аргументе {}", i + 1)),
    }
}
fn int(args: &[Value], i: usize) -> Result<i64, String> {
    args.get(i)
        .and_then(Value::as_number)
        .filter(|n| n.is_integer())
        .and_then(|n| n.to_i64())
        .ok_or_else(|| format!("Ожидается целое в аргументе {}", i + 1))
}
fn utf8(data: Vec<u8>) -> NativeResult {
    String::from_utf8(data)
        .map(Value::String)
        .map_err(|_| "Данные не образуют строку UTF-8".into())
}

fn tcp_write(s: &Sockets, a: &[Value], bytes: &[u8]) -> NativeResult {
    let sock = s.get(int(a, 0)?)?;
    let Socket::Stream(stream) = &*sock else {
        return Err("Ожидается TCP-соединение".into());
    };

    (&*stream).write_all(bytes).map_err(|e| e.to_string())?;
    Ok((bytes.len() as i64).into())
}
fn tcp_read_exact(s: &Sockets, a: &[Value]) -> Result<Vec<u8>, String> {
    let sock = s.get(int(a, 0)?)?;
    let Socket::Stream(stream) = &*sock else {
        return Err("Ожидается TCP-соединение".into());
    };
    let n = int(a, 1)?;
    if !(1..=1048576).contains(&n) {
        return Err("Ожидается от 1 до 1048576 байтов".into());
    }
    let mut buf = vec![0; n as usize];
    (&*stream).read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}
fn udp_send_to(s: &Sockets, a: &[Value], bytes: &[u8]) -> NativeResult {
    let sock = s.get(int(a, 0)?)?;
    let Socket::Datagram(udp, _) = &*sock else {
        return Err("Ожидается UDP-сокет".into());
    };
    let n = udp.send_to(bytes, text(a, 1)?).map_err(|e| e.to_string())?;
    Ok((n as i64).into())
}
fn udp_read(s: &Sockets, a: &[Value]) -> Result<Vec<u8>, String> {
    let sock = s.get(int(a, 0)?)?;
    let Socket::Datagram(udp, last) = &*sock else {
        return Err("Ожидается UDP-сокет".into());
    };
    let mut buf = vec![0; 65536];
    let (n, peer) = udp.recv_from(&mut buf).map_err(|e| e.to_string())?;
    *last.lock().map_err(|_| "Адрес недоступен")? = Some(peer);
    buf.truncate(n);
    Ok(buf)
}

pub(super) fn functions() -> Vec<LibFunctionDef> {
    use TypeKind::{Int64 as I, String as S};
    let sockets = Arc::new(Sockets::default());
    let define = |name: &'static str,
                  alias: &'static str,
                  params: Vec<(&'static str, TypeKind)>,
                  ret: Option<TypeKind>,
                  run: fn(&Sockets, &[Value]) -> NativeResult| {
        let mut f = LibFunctionDef::new(name).with_aliases(vec![Arc::from(alias)]);
        for (key, t) in params {
            f = f.with_param(LibParamDef::value(key, t))
        }
        f = match ret {
            Some(t) => f.returns(t),
            None => f.as_procedure(),
        };
        let session = sockets.clone();
        f.with_handler(move |args| run(&session, args))
    };
    let id = ("сокет", I);
    let addr = ("адрес", S);
    let data = ("данные", S);
    let byte_type = TypeKind::Array(Box::new(TypeKind::UInt8));
    let buffer = ("буфер", byte_type.clone());
    vec![
        define(
            "http_сервер",
            "http_bind",
            vec![addr.clone(), ("лимит", I)],
            Some(I),
            |s, a| {
                s.insert(Socket::HttpServer(super::concurrent::Server::bind(
                    text(a, 0)?,
                    int(a, 1)?,
                )?))
            },
        ),
        define(
            "http_статика",
            "http_static",
            vec![id.clone(), ("путь", S), ("тип", S), ("тело", S)],
            Some(TypeKind::Bool),
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                let Socket::HttpServer(server) = &*sock else {
                    return Err("Ожидается HTTP-сервер".into());
                };
                server.register(text(a, 1)?, text(a, 2)?, text(a, 3)?)?;
                Ok(true.into())
            },
        ),
        define(
            "http_принять",
            "http_accept",
            vec![id.clone()],
            Some(I),
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                if let Socket::HttpServer(server) = &*sock {
                    let (stream, request) = server.next()?;
                    return s.insert(Socket::HttpRequest(
                        configure(stream)?,
                        Mutex::new(Some(request)),
                    ));
                }
                let Socket::Listener(listener) = &*sock else {
                    return Err("Ожидается TCP-сервер".into());
                };
                s.insert(Socket::Stream(accept_with_limit(listener, None)?))
            },
        ),
        define(
            "http_прочитать",
            "http_read",
            vec![id.clone()],
            Some(TypeKind::Array(Box::new(S))),
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                if let Socket::HttpRequest(stream, slot) = &*sock {
                    let request = slot
                        .lock()
                        .map_err(|_| "Запрос недоступен")?
                        .take()
                        .ok_or("Запрос уже прочитан")?;
                    return Ok(super::server::deliver(stream, request));
                }
                let Socket::Stream(stream) = &*sock else {
                    return Err("Ожидается TCP-соединение".into());
                };
                Ok(super::server::request(stream))
            },
        ),
        define(
            "http_ответить",
            "http_respond",
            vec![id.clone(), ("код", I), ("тип", S), ("тело", S)],
            Some(TypeKind::Bool),
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                let (Socket::Stream(stream) | Socket::HttpRequest(stream, _)) = &*sock else {
                    return Err("Ожидается TCP-соединение".into());
                };
                let code = int(a, 1)?;
                let mime = text(a, 2)?;
                if !(200..=599).contains(&code) || !super::server::valid_mime(mime) {
                    return Err("Неверный статус или тип HTTP-ответа".into());
                }
                Ok(super::server::respond(stream, code as u16, mime, text(a, 3)?).into())
            },
        ),
        define(
            "tcp_открыть",
            "tcp_open",
            vec![addr.clone()],
            Some(I),
            |s, a| s.insert(Socket::Stream(connect(text(a, 0)?)?)),
        ),
        define(
            "tcp_сервер",
            "tcp_bind",
            vec![addr.clone()],
            Some(I),
            |s, a| {
                s.insert(Socket::Listener(
                    TcpListener::bind(text(a, 0)?).map_err(|e| e.to_string())?,
                ))
            },
        ),
        define(
            "tcp_принять",
            "tcp_accept",
            vec![id.clone()],
            Some(I),
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                let Socket::Listener(listener) = &*sock else {
                    return Err("Ожидается TCP-сервер".into());
                };
                s.insert(Socket::Stream(accept(listener)?))
            },
        ),
        define(
            "tcp_записать",
            "tcp_write",
            vec![id.clone(), data.clone()],
            Some(I),
            |s, a| tcp_write(s, a, text(a, 1)?.as_bytes()),
        ),
        define(
            "tcp_записать_байты",
            "tcp_write_bytes",
            vec![id.clone(), buffer.clone()],
            Some(I),
            |s, a| tcp_write(s, a, &a.get(1).ok_or("Ожидается буфер")?.checked_bytes()?),
        ),
        define(
            "tcp_прочитать",
            "tcp_read_exact",
            vec![id.clone(), ("байты", I)],
            Some(S),
            |s, a| utf8(tcp_read_exact(s, a)?),
        ),
        define(
            "tcp_прочитать_байты",
            "tcp_read_bytes",
            vec![id.clone(), ("байты", I)],
            Some(byte_type.clone()),
            |s, a| Ok(Value::Bytes(tcp_read_exact(s, a)?)),
        ),
        define(
            "udp_открыть",
            "udp_bind",
            vec![addr.clone()],
            Some(I),
            |s, a| {
                let udp = UdpSocket::bind(text(a, 0)?).map_err(|e| e.to_string())?;
                udp.set_read_timeout(Some(TIMEOUT))
                    .and_then(|_| udp.set_write_timeout(Some(TIMEOUT)))
                    .map_err(|e| e.to_string())?;
                s.insert(Socket::Datagram(udp, Mutex::default()))
            },
        ),
        define(
            "udp_послать",
            "udp_send_to",
            vec![id.clone(), addr.clone(), data],
            Some(I),
            |s, a| udp_send_to(s, a, text(a, 2)?.as_bytes()),
        ),
        define(
            "udp_послать_байты",
            "udp_send_bytes",
            vec![id.clone(), addr.clone(), buffer],
            Some(I),
            |s, a| udp_send_to(s, a, &a.get(2).ok_or("Ожидается буфер")?.checked_bytes()?),
        ),
        define(
            "udp_прочитать",
            "udp_read",
            vec![id.clone()],
            Some(S),
            |s, a| utf8(udp_read(s, a)?),
        ),
        define(
            "udp_прочитать_байты",
            "udp_read_bytes",
            vec![id.clone()],
            Some(byte_type.clone()),
            |s, a| Ok(Value::Bytes(udp_read(s, a)?)),
        ),
        define(
            "сокет_отправитель",
            "socket_peer",
            vec![id.clone()],
            Some(S),
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                let peer = match &*sock {
                    Socket::Stream(stream) | Socket::HttpRequest(stream, _) => {
                        stream.peer_addr().map_err(|e| e.to_string())?
                    }
                    Socket::Datagram(_, last) => last
                        .lock()
                        .map_err(|_| "Адрес недоступен")?
                        .ok_or("Нет полученных датаграмм")?,
                    _ => return Err("Нет соединения".into()),
                };
                Ok(peer.to_string().into())
            },
        ),
        define(
            "сокет_адрес",
            "socket_addr",
            vec![id.clone()],
            Some(S),
            |s, a| {
                let addr = match &*s.get(int(a, 0)?)? {
                    Socket::HttpServer(server) => Ok(server.address),
                    Socket::Stream(stream) | Socket::HttpRequest(stream, _) => stream.local_addr(),
                    Socket::Listener(listener) => listener.local_addr(),
                    Socket::Datagram(udp, _) => udp.local_addr(),
                }
                .map_err(|e| e.to_string())?;
                Ok(addr.to_string().into())
            },
        ),
        define(
            "сокет_закрыть",
            "socket_close",
            vec![id],
            None,
            |s, a| {
                let id = int(a, 0)?;
                let socket =
                    s.0.lock()
                        .map_err(|_| "Таблица сокетов недоступна")?
                        .sockets
                        .remove(&id)
                        .ok_or_else(|| format!("Нет открытого сокета {id}"))?;
                if let Socket::HttpServer(server) = &*socket {
                    server.stop();
                }
                Ok(Value::Null)
            },
        ),
    ]
}
