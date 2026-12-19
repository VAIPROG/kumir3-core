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
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).map_err(|e| e.to_string())?;
                return configure(stream);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if start.elapsed() >= TIMEOUT {
                    return Err("Истекло время ожидания TCP".into());
                }
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

enum Socket {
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
        .and_then(Value::as_int)
        .ok_or_else(|| format!("Ожидается целое в аргументе {}", i + 1))
}
fn utf8(data: Vec<u8>) -> NativeResult {
    String::from_utf8(data)
        .map(Value::String)
        .map_err(|_| "Данные не образуют строку UTF-8".into())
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
    vec![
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
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                let Socket::Stream(stream) = &*sock else {
                    return Err("Ожидается TCP-соединение".into());
                };
                let bytes = text(a, 1)?.as_bytes();
                (&*stream).write_all(bytes).map_err(|e| e.to_string())?;
                Ok((bytes.len() as i64).into())
            },
        ),
        define(
            "tcp_прочитать",
            "tcp_read_exact",
            vec![id.clone(), ("байты", I)],
            Some(S),
            |s, a| {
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
                utf8(buf)
            },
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
            vec![id.clone(), addr, data],
            Some(I),
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                let Socket::Datagram(udp, _) = &*sock else {
                    return Err("Ожидается UDP-сокет".into());
                };
                let n = udp
                    .send_to(text(a, 2)?.as_bytes(), text(a, 1)?)
                    .map_err(|e| e.to_string())?;
                Ok((n as i64).into())
            },
        ),
        define(
            "udp_прочитать",
            "udp_read",
            vec![id.clone()],
            Some(S),
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                let Socket::Datagram(udp, last) = &*sock else {
                    return Err("Ожидается UDP-сокет".into());
                };
                let mut buf = vec![0; 65536];
                let (n, peer) = udp.recv_from(&mut buf).map_err(|e| e.to_string())?;
                *last.lock().map_err(|_| "Адрес недоступен")? = Some(peer);
                buf.truncate(n);
                utf8(buf)
            },
        ),
        define(
            "сокет_отправитель",
            "socket_peer",
            vec![id.clone()],
            Some(S),
            |s, a| {
                let sock = s.get(int(a, 0)?)?;
                let peer = match &*sock {
                    Socket::Stream(stream) => stream.peer_addr().map_err(|e| e.to_string())?,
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
                    Socket::Stream(stream) => stream.local_addr(),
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
                s.0.lock()
                    .map_err(|_| "Таблица сокетов недоступна")?
                    .sockets
                    .remove(&id)
                    .ok_or_else(|| format!("Нет открытого сокета {id}"))?;
                Ok(Value::Null)
            },
        ),
    ]
}
