//! The only way to the network of a download that a phone asked for.
//!
//! A link is checked before it is given to yt-dlp, but it is yt-dlp that connects: to where the
//! page says, to where that redirects, and after asking for each name again. It is another
//! program, so nothing here sees its connections. What it does offer is a proxy for all of them.
//! This is that proxy: it runs in this process while the download does, asks for each name itself
//! and connects only to the addresses it has just checked ([`pt_domain::web`]). It also counts
//! what arrives, because a site does not always say how large a video is.
//!
//! It holds back a program that does what it is told. One that was replaced, or taken over by what
//! it reads, could connect without asking: only the system can stop that, with a sandbox around
//! the process (an AppContainer in Windows, a network namespace in Linux), which takes native code
//! or privileges that PhonoTrainer does not have.

use std::{
    fmt,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use pt_domain::{
    ports::NameResolver,
    web::{LinkError, public_addresses},
};
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// To say where it wants to go.
const HEAD_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_HEAD: usize = 64 * 1024;
/// yt-dlp uses one or two.
const MAX_CONNECTIONS: usize = 64;

type Dial = fn(&SocketAddr) -> io::Result<TcpStream>;

/// Open until it is dropped.
pub(crate) struct Gate {
    address: SocketAddr,
    shared: Arc<Shared>,
}

struct Shared {
    names: Arc<dyn NameResolver>,
    dial: Dial,
    budget: u64,
    received: AtomicU64,
    connections: AtomicUsize,
    refused: AtomicBool,
    unreachable: AtomicBool,
    closed: AtomicBool,
}

impl fmt::Debug for Gate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Gate")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl Gate {
    /// `budget` is how many bytes may come through it.
    pub(crate) fn open(names: Arc<dyn NameResolver>, budget: u64) -> io::Result<Self> {
        Self::open_with(names, budget, |address| {
            TcpStream::connect_timeout(address, CONNECT_TIMEOUT)
        })
    }

    fn open_with(names: Arc<dyn NameResolver>, budget: u64, dial: Dial) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let shared = Arc::new(Shared {
            names,
            dial,
            budget,
            received: AtomicU64::new(0),
            connections: AtomicUsize::new(0),
            refused: AtomicBool::new(false),
            unreachable: AtomicBool::new(false),
            closed: AtomicBool::new(false),
        });
        thread::Builder::new().name("gate".to_owned()).spawn({
            let shared = Arc::clone(&shared);
            move || accept(&listener, &shared)
        })?;
        Ok(Self { address, shared })
    }

    /// Any program of this computer can use it while it is open, to reach what it could reach
    /// without it.
    pub(crate) fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Something wanted to go to an address that is not public.
    pub(crate) fn has_refused(&self) -> bool {
        self.shared.refused.load(Ordering::Relaxed)
    }

    /// Some host was not found, or did not answer.
    pub(crate) fn was_unreachable(&self) -> bool {
        self.shared.unreachable.load(Ordering::Relaxed)
    }

    /// More came than there was room for. Nothing else will.
    pub(crate) fn is_spent(&self) -> bool {
        self.shared.is_spent()
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::Relaxed);
        // It is waiting for a connection, and this is one. Those that are open end with the
        // program that opened them.
        if let Err(error) = TcpStream::connect_timeout(&self.address, Duration::from_secs(1)) {
            tracing::debug!(%error, "the gate of a download was already closed");
        }
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    for client in listener.incoming() {
        if shared.closed.load(Ordering::Relaxed) {
            return;
        }
        let Ok(client) = client else {
            // Such as too many open files, which would fail again at once.
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        if shared.connections.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
            shared.connections.fetch_sub(1, Ordering::Relaxed);
            continue;
        }
        let of_thread = Arc::clone(shared);
        let spawned = thread::Builder::new()
            .name("gate".to_owned())
            .spawn(move || {
                if let Err(error) = of_thread.serve(&client) {
                    tracing::debug!(%error, "a connection of a download ended");
                }
                of_thread.connections.fetch_sub(1, Ordering::Relaxed);
            });
        if spawned.is_err() {
            shared.connections.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

impl Shared {
    fn is_spent(&self) -> bool {
        self.received.load(Ordering::Relaxed) > self.budget
    }

    /// One request, or one tunnel.
    fn serve(&self, client: &TcpStream) -> io::Result<()> {
        client.set_read_timeout(Some(HEAD_TIMEOUT))?;
        let received = read_head(client)?;
        let Some(asked) = Asked::parse(&received) else {
            return answer(client, "400 Bad Request");
        };
        let server = match self.reach(&asked.host, asked.port) {
            Ok(server) => server,
            Err(LinkError::Refused) => {
                tracing::warn!("a download wanted to go to an address that is not public");
                self.refused.store(true, Ordering::Relaxed);
                return answer(client, "403 Forbidden");
            }
            Err(LinkError::Invalid | LinkError::Unresolved) => {
                self.unreachable.store(true, Ordering::Relaxed);
                return answer(client, "502 Bad Gateway");
            }
        };
        client.set_read_timeout(None)?;
        match &asked.head {
            Some(head) => (&server).write_all(head.as_bytes())?,
            None => {
                let mut client = client;
                client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
            }
        }
        (&server).write_all(asked.rest)?;
        self.relay(client, &server)
    }

    fn reach(&self, host: &str, port: u16) -> Result<TcpStream, LinkError> {
        let addresses = public_addresses(host, &*self.names)?;
        addresses
            .into_iter()
            .find_map(|address| (self.dial)(&SocketAddr::new(address, port)).ok())
            .ok_or(LinkError::Unresolved)
    }

    fn relay(&self, client: &TcpStream, server: &TcpStream) -> io::Result<()> {
        let (from, to) = (client.try_clone()?, server.try_clone()?);
        thread::Builder::new()
            .name("gate".to_owned())
            .spawn(move || {
                let _ = io::copy(&mut &from, &mut &to);
                // Whoever asked has gone: the other direction must not wait for the server.
                let _ = to.shutdown(Shutdown::Both);
            })?;
        let ended = self.bring(server, client);
        // What was written still arrives. If all went well it is the end for the client, which
        // closes, and with that ends the thread above.
        client.shutdown(match ended {
            Ok(()) => Shutdown::Write,
            Err(_) => Shutdown::Both,
        })?;
        ended
    }

    fn bring(&self, mut server: &TcpStream, mut client: &TcpStream) -> io::Result<()> {
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let read = match server.read(&mut buffer) {
                Ok(0) => return Ok(()),
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            self.received.fetch_add(read as u64, Ordering::Relaxed);
            if self.is_spent() {
                return Err(io::ErrorKind::QuotaExceeded.into());
            }
            client.write_all(&buffer[..read])?;
        }
    }
}

/// Where a request wants to go.
#[derive(Debug, PartialEq, Eq)]
struct Asked<'a> {
    host: String,
    port: u16,
    /// What to tell the server, or nothing when it is a tunnel.
    head: Option<String>,
    /// What came after the head.
    rest: &'a [u8],
}

impl<'a> Asked<'a> {
    fn parse(received: &'a [u8]) -> Option<Self> {
        let end = end_of_head(received)?;
        let (head, rest) = (str::from_utf8(&received[..end]).ok()?, &received[end..]);
        let (first, headers) = head.split_once("\r\n")?;
        let mut words = first.split(' ');
        let (method, target, version) = (words.next()?, words.next()?, words.next()?);
        if method == "CONNECT" {
            let (host, port) = target.rsplit_once(':')?;
            return Some(Self {
                host: host.to_owned(),
                port: port.parse().ok()?,
                head: None,
                rest,
            });
        }
        let url = Url::parse(target)
            .ok()
            .filter(|url| url.scheme() == "http")?;
        let after_scheme = target.split_once("://")?.1;
        // As it was written: some addresses are signed.
        let path = after_scheme.find(['/', '?']).map(|at| &after_scheme[at..]);
        let path = match path {
            Some(path) if path.starts_with('/') => path.to_owned(),
            path => format!("/{}", path.unwrap_or_default()),
        };
        // One request in each connection: another one could be for another host.
        let is_kept = |line: &&str| {
            let name = line.split(':').next().unwrap_or_default().trim();
            !line.is_empty()
                && ![
                    "connection",
                    "keep-alive",
                    "proxy-connection",
                    "proxy-authorization",
                ]
                .iter()
                .any(|dropped| name.eq_ignore_ascii_case(dropped))
        };
        let headers: String = headers
            .split("\r\n")
            .filter(is_kept)
            .map(|line| format!("{line}\r\n"))
            .collect();
        Some(Self {
            host: url.host_str()?.to_owned(),
            port: url.port_or_known_default()?,
            head: Some(format!(
                "{method} {path} {version}\r\n{headers}Connection: close\r\n\r\n"
            )),
            rest,
        })
    }
}

fn read_head(mut client: &TcpStream) -> io::Result<Vec<u8>> {
    let mut received = Vec::new();
    let mut buffer = [0; 4096];
    while end_of_head(&received).is_none() {
        let read = client.read(&mut buffer)?;
        if read == 0 || received.len() > MAX_HEAD {
            return Err(io::ErrorKind::InvalidData.into());
        }
        received.extend_from_slice(&buffer[..read]);
    }
    Ok(received)
}

fn end_of_head(received: &[u8]) -> Option<usize> {
    let end = received.windows(4).position(|four| four == b"\r\n\r\n")?;
    Some(end + 4)
}

fn answer(mut client: &TcpStream, status: &str) -> io::Result<()> {
    write!(
        client,
        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}

#[cfg(test)]
mod tests {
    use std::{net::IpAddr, sync::OnceLock, time::Instant};

    use super::*;

    struct Names;

    impl NameResolver for Names {
        fn addresses(&self, host: &str) -> io::Result<Vec<IpAddr>> {
            let address = match host {
                "public.example" => "8.8.8.8",           // hygiene: test-vector
                "router.example" => "192.168.1.1",       // hygiene: test-vector
                "metadata.example" => "169.254.169.254", // hygiene: test-vector
                "silent.example" => "8.8.4.4",           // hygiene: test-vector
                _ => return Err(io::ErrorKind::NotFound.into()),
            };
            Ok(vec![address.parse().unwrap()])
        }
    }

    /// A server of this computer, which answers with the head of the request it gets.
    fn server() -> SocketAddr {
        static SERVER: OnceLock<SocketAddr> = OnceLock::new();
        *SERVER.get_or_init(|| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            thread::spawn(move || {
                for client in listener.incoming().flatten() {
                    thread::spawn(move || {
                        let head = read_head(&client).unwrap();
                        let mut client = &client;
                        write!(client, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n").unwrap();
                        client.write_all(&head).unwrap();
                    });
                }
            });
            address
        })
    }

    /// Takes the public address of the tests to that server. No test goes to the network.
    fn dial(address: &SocketAddr) -> io::Result<TcpStream> {
        match address.to_string().as_str() {
            "8.8.8.8:80" | "8.8.8.8:443" => TcpStream::connect(server()), // hygiene: test-vector
            _ => Err(io::ErrorKind::ConnectionRefused.into()),
        }
    }

    fn gate(budget: u64) -> Gate {
        Gate::open_with(Arc::new(Names), budget, dial).unwrap()
    }

    fn say(gate: &Gate, text: &str) -> String {
        let mut stream = TcpStream::connect(gate.address).unwrap();
        stream.write_all(text.as_bytes()).unwrap();
        let mut answer = Vec::new();
        // A connection that is cut gives what had arrived.
        let _ = stream.read_to_end(&mut answer);
        String::from_utf8(answer).unwrap()
    }

    #[test]
    fn a_request_goes_to_its_host_without_what_is_for_the_proxy() {
        let gate = gate(u64::MAX);
        let answer = say(
            &gate,
            "GET http://public.example/a%2Fb?sig=x'y HTTP/1.1\r\nHost: public.example\r\n\
             Proxy-Connection: keep-alive\r\nConnection: keep-alive\r\nRange: bytes=0-\r\n\r\n",
        );
        assert!(
            answer.ends_with(
                "\r\n\r\nGET /a%2Fb?sig=x'y HTTP/1.1\r\nHost: public.example\r\n\
                 Range: bytes=0-\r\nConnection: close\r\n\r\n"
            ),
            "{answer}"
        );
        assert!(!gate.has_refused() && !gate.was_unreachable() && !gate.is_spent());
    }

    #[test]
    fn a_tunnel_carries_what_it_is_given() {
        let gate = gate(u64::MAX);
        // The second head may come with the first.
        let answer = say(
            &gate,
            "CONNECT public.example:443 HTTP/1.1\r\nHost: public.example:443\r\n\r\n\
             GET / HTTP/1.1\r\n\r\n",
        );
        assert!(answer.starts_with("HTTP/1.1 200 Connection established\r\n\r\nHTTP/1.1 200 OK"));
        assert!(answer.ends_with("GET / HTTP/1.1\r\n\r\n"), "{answer}");
    }

    #[test]
    fn what_is_not_public_is_refused_however_it_is_asked_for() {
        for target in [
            "router.example:443",
            "metadata.example:80",
            "127.0.0.1:80",
            "2130706433:80",
            "[::1]:443",
            "[::ffff:10.0.0.1]:443", // hygiene: test-vector
        ] {
            let gate = gate(u64::MAX);
            let answer = say(&gate, &format!("CONNECT {target} HTTP/1.1\r\n\r\n"));
            assert!(answer.starts_with("HTTP/1.1 403 "), "{target}: {answer}");
            assert!(gate.has_refused(), "{target}");
        }
        let gate = gate(u64::MAX);
        let answer = say(
            &gate,
            "GET http://localhost.router.example/ HTTP/1.1\r\n\r\n",
        );
        assert!(answer.starts_with("HTTP/1.1 502 "));
        let answer = say(&gate, "GET http://router.example/ HTTP/1.1\r\n\r\n");
        assert!(answer.starts_with("HTTP/1.1 403 "));
        assert!(gate.has_refused());
    }

    #[test]
    fn a_host_that_does_not_answer_is_not_one_that_is_refused() {
        for host in ["nobody.example", "silent.example"] {
            let gate = gate(u64::MAX);
            let answer = say(&gate, &format!("CONNECT {host}:443 HTTP/1.1\r\n\r\n"));
            assert!(answer.starts_with("HTTP/1.1 502 "), "{answer}");
            assert!(gate.was_unreachable() && !gate.has_refused());
        }
    }

    #[test]
    fn only_the_web_goes_through() {
        let gate = gate(u64::MAX);
        for request in [
            "GET ftp://public.example/ HTTP/1.1\r\n\r\n",
            "GET https://public.example/ HTTP/1.1\r\n\r\n",
            "GET /path HTTP/1.1\r\nHost: public.example\r\n\r\n",
            "CONNECT public.example HTTP/1.1\r\n\r\n",
            "CONNECT public.example:99999 HTTP/1.1\r\n\r\n",
            "nonsense\r\n\r\n",
        ] {
            let answer = say(&gate, request);
            assert!(answer.starts_with("HTTP/1.1 400 "), "{request}: {answer}");
        }
    }

    #[test]
    fn nothing_comes_once_the_budget_is_spent() {
        let gate = gate(100);
        let long = format!(
            "GET http://public.example/{} HTTP/1.1\r\n\r\n",
            "a".repeat(200)
        );
        let answer = say(&gate, &long);
        assert!(!answer.contains("aaa"), "{answer}");
        assert!(gate.is_spent());
    }

    #[test]
    fn a_dropped_gate_is_closed() {
        let gate = gate(u64::MAX);
        let address = gate.address;
        drop(gate);
        let start = Instant::now();
        while TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok() {
            assert!(start.elapsed() < Duration::from_secs(10), "still open");
            thread::sleep(Duration::from_millis(10));
        }
    }
}
