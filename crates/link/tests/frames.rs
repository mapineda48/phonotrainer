//! What the computer does with a body that it does not want, seen from HTTP/2. For OkHttp a stream
//! that is reset is a connection that is no longer good, and hyper does not tell its client.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{future::poll_fn, time::Duration};

use h2::{
    Reason, SendStream,
    client::{SendRequest, handshake},
};
use hyper::{Request, body::Bytes};
use serde_json::Value;
use tokio::{io::duplex, time::timeout};

use common::{
    library::FakeLibrary,
    phone::{Dial, Key},
    place::Place,
};

const PIECE: usize = 8 << 20;
const KEY: &str = "00000000-0000-4000-8000-000000000003";

async fn connect(place: &Place, key: &Key) -> SendRequest<Bytes> {
    let (phone, computer) = duplex(64 * 1024);
    place.serve(computer);
    let stream = Dial::with(key).tls(phone).await.unwrap();
    let (requests, connection) = handshake(stream).await.unwrap();
    tokio::spawn(connection);
    requests
}

/// Says that so many bytes are coming, and gives the answer that comes before them.
async fn announce(
    requests: &mut SendRequest<Bytes>,
    method: &str,
    path: &str,
    bytes: usize,
) -> (u16, Value, SendStream<Bytes>) {
    let request = Request::builder()
        .method(method)
        .uri(format!("https://computer.invalid/api/phone/{path}"))
        .header("content-type", "application/offset+octet-stream")
        .header("upload-offset", "0")
        .header("content-length", bytes)
        .body(())
        .unwrap();
    let (answer, body) = requests.send_request(request, bytes == 0).unwrap();
    let (head, mut content) = answer.await.unwrap().into_parts();
    let mut text = Vec::new();
    while let Some(part) = content.data().await {
        let part = part.unwrap();
        content.flow_control().release_capacity(part.len()).unwrap();
        text.extend_from_slice(&part);
    }
    let text = serde_json::from_slice(&text).unwrap();
    (head.status.as_u16(), text, body)
}

/// Nothing if the computer never wants all of it.
async fn send(body: &mut SendStream<Bytes>, mut bytes: usize) -> Option<()> {
    while bytes > 0 {
        body.reserve_capacity(bytes.min(64 * 1024));
        let room = timeout(
            Duration::from_secs(60),
            poll_fn(|cx| body.poll_capacity(cx)),
        );
        let room = room.await.ok()??.ok()?;
        bytes -= room;
        body.send_data(vec![7; room].into(), bytes == 0).ok()?;
    }
    Some(())
}

#[tokio::test(start_paused = true)]
async fn a_piece_that_is_refused_is_read_and_its_stream_ends_well() {
    let key = Key::new();
    let place = Place::new(FakeLibrary::new([]), &[&key]).await;
    let mut requests = connect(&place, &key).await;
    for (method, path, bytes, status, code) in [
        (
            "PATCH",
            format!("uploads/{KEY}"),
            PIECE,
            404,
            "unknown_upload",
        ),
        ("PUT", format!("uploads/{KEY}"), 1, 404, "unknown_upload"),
        ("POST", "jobs/link".into(), 20_000, 413, "too_large"),
        ("POST", "nowhere".into(), 100, 404, "unknown_route"),
    ] {
        let (answered, content, mut body) = announce(&mut requests, method, &path, bytes).await;
        assert_eq!((answered, &content["code"]), (status, &code.into()));
        // It was refused before a byte of it was there, and the computer takes them all.
        assert_eq!(send(&mut body, bytes).await, Some(()), "{path}");
        let reset = timeout(Duration::from_secs(1), poll_fn(|cx| body.poll_reset(cx)));
        assert!(!matches!(reset.await, Ok(Ok(_))), "{path}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_large_body_that_is_refused_is_reset_after_the_whole_answer() {
    let key = Key::new();
    let place = Place::new(FakeLibrary::new([]), &[&key]).await;
    let mut requests = connect(&place, &key).await;
    let path = format!("uploads/{KEY}");
    for bytes in [PIECE + 1, 2 << 30] {
        let (status, content, mut body) = announce(&mut requests, "PUT", &path, bytes).await;
        assert_eq!((status, &content["code"]), (404, &"unknown_upload".into()));
        let reset = timeout(Duration::from_secs(1), poll_fn(|cx| body.poll_reset(cx)));
        assert_eq!(reset.await.unwrap().unwrap(), Reason::NO_ERROR);
        // The rest of the connection goes on: what else the phone was doing is not lost.
        let (status, _, _) = announce(&mut requests, "GET", "hello", 0).await;
        assert_eq!(status, 200);
    }
}
