//! A web server inside the test, which answers whatever the test wants: also badly.

use std::{
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use sha2::{Digest, Sha256};

#[derive(Clone, Debug)]
pub(crate) struct Request {
    pub(crate) path: String,
    /// First byte asked for.
    pub(crate) from: Option<usize>,
    pub(crate) headers: Vec<String>,
}

pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) headers: Vec<String>,
    pub(crate) body: Vec<u8>,
    /// Then the server goes silent instead of closing the connection.
    pub(crate) stalls: bool,
}

impl Reply {
    pub(crate) fn status(status: u16) -> Self {
        Self {
            status,
            headers: vec!["Content-Length: 0".into()],
            body: Vec::new(),
            stalls: false,
        }
    }

    /// The file, or the part of it that was asked for.
    pub(crate) fn file(content: &[u8], request: &Request) -> Self {
        match request.from {
            Some(from) if from < content.len() => Self {
                status: 206,
                headers: vec![
                    format!("Content-Length: {}", content.len() - from),
                    format!(
                        "Content-Range: bytes {from}-{}/{}",
                        content.len() - 1,
                        content.len()
                    ),
                ],
                body: content[from..].to_vec(),
                stalls: false,
            },
            Some(_) => Self::status(416),
            None => Self::whole(content),
        }
    }

    /// The file from the start, whatever was asked for.
    pub(crate) fn whole(content: &[u8]) -> Self {
        Self {
            status: 200,
            headers: vec![format!("Content-Length: {}", content.len())],
            body: content.to_vec(),
            stalls: false,
        }
    }

    /// Announces everything and sends only this many bytes.
    pub(crate) fn cut_after(mut self, bytes: usize) -> Self {
        self.body.truncate(bytes);
        self
    }

    pub(crate) fn stalled_after(mut self, bytes: usize) -> Self {
        self.stalls = true;
        self.cut_after(bytes)
    }

    pub(crate) fn without_length(mut self) -> Self {
        self.headers.clear();
        self
    }
}

pub(crate) struct Server {
    address: SocketAddr,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    /// `answer` also gets how many requests came before this one.
    pub(crate) fn start(answer: impl Fn(&Request, usize) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        let answer = Arc::new(answer);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (seen, answer) = (Arc::clone(&seen), Arc::clone(&answer));
                thread::spawn(move || {
                    let request = read(&stream)?;
                    let before = {
                        let mut seen = seen.lock().unwrap();
                        seen.push(request.clone());
                        seen.len() - 1
                    };
                    write(stream, &answer(&request, before))
                });
            }
        });
        Self { address, requests }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://{}/{path}", self.address)
    }

    pub(crate) fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

fn read(stream: &TcpStream) -> Option<Request> {
    let mut lines = BufReader::new(stream).lines().map_while(Result::ok);
    let path = lines.next()?.split(' ').nth(1)?.to_owned();
    let headers: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
    let from = headers.iter().find_map(|header| {
        let (name, value) = header.split_once(": ")?;
        let from = value.strip_prefix("bytes=")?.strip_suffix('-')?;
        name.eq_ignore_ascii_case("range")
            .then(|| from.parse().ok())?
    });
    Some(Request {
        path,
        from,
        headers,
    })
}

fn write(mut stream: TcpStream, reply: &Reply) -> Option<()> {
    write!(stream, "HTTP/1.1 {} Status\r\n", reply.status).ok()?;
    for header in &reply.headers {
        write!(stream, "{header}\r\n").ok()?;
    }
    write!(stream, "Connection: close\r\n\r\n").ok()?;
    stream.write_all(&reply.body).ok()?;
    if reply.stalls {
        thread::sleep(Duration::from_secs(20));
    }
    Some(())
}

/// Bytes that differ from one another, more than fit in a few network reads.
pub(crate) fn content() -> Vec<u8> {
    (0..600_000_u32)
        .map(|index| (index.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect()
}

pub(crate) fn sha256(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
