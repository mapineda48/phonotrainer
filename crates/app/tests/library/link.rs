//! The library behind the routes of the link: what a phone gets of it at the other end of a real
//! session, over a pipe in memory.

#[allow(dead_code, unreachable_pub)]
#[path = "../../../link/tests/common/memory_secrets.rs"]
mod memory_secrets;
#[allow(dead_code, unreachable_pub)]
#[path = "../../../link/tests/common/phone.rs"]
mod session;

use std::{fs, sync::Arc, time::Duration};

use pt_app::phone::PhoneAccess;
use pt_domain::{job::JobId, ports::PhoneLibrary};
use pt_link::{
    Computer, Devices, LibraryRoutes, Link, Secret, SecretError, SecretStore, Transport, WallClock,
};
use serde_json::{Value, json};
use tokio::{io::duplex, time::sleep};

use self::{
    memory_secrets::MemorySecrets,
    session::{Dial, Key, Reply, Session},
};
use crate::{
    fakes::{Place, finished},
    phone::{Inspector, Names},
};

const FILE: &[u8] = b"a video of a phone";
/// Of [`FILE`].
const SHA256: &str = "3f41f16c6287b05be5257e0309ec52490674ebaf8507e1d261ca915e2d6ac95b";
const KEY: &str = "00000000-0000-4000-8000-000000000001";

/// Everything that the phone receives, to look into it at the end.
struct Phone {
    session: Session,
    heard: String,
}

impl Phone {
    async fn ask(&mut self, method: &str, path: &str, body: &[u8]) -> Reply {
        let path = format!("/api/phone/{path}");
        let reply = self.session.ask(method, &path, &[], body.to_vec()).await;
        self.heard.push_str(&String::from_utf8_lossy(&reply.body));
        self.heard.push_str(&format!("{:?}\n", reply.headers));
        reply
    }

    async fn library(&mut self) -> Value {
        loop {
            let library = self.ask("GET", "library", b"").await.json();
            if !library.to_string().contains("\"preparing\"") {
                return library;
            }
            sleep(Duration::from_millis(5)).await;
        }
    }
}

/// One of the listing. The ids of what is made in the same second have no order.
fn job<'a>(library: &'a Value, id: &JobId) -> &'a Value {
    let mut jobs = library["jobs"].as_array().unwrap().iter();
    jobs.find(|job| job["id"] == id.as_str()).unwrap()
}

#[tokio::test]
async fn a_phone_uses_the_library_and_does_not_learn_where_it_is() {
    let place = Place::new();
    let library = Arc::new(place.open());
    let old = library.create(place.file("clip.mp4")).unwrap().id;
    finished(&library, &old);
    // As the first version wrote them.
    let document = place.root().join(old.as_str()).join("analysis.json");
    let mut analysis: Value = serde_json::from_slice(&fs::read(&document).unwrap()).unwrap();
    let reason = format!("RuntimeError: {}: no such file", document.display());
    analysis["meta"]["dialogue_separation"]["error"] = reason.into();
    fs::write(&document, analysis.to_string()).unwrap();
    let failed = library.create(place.file("broken.mp4")).unwrap().id;
    finished(&library, &failed);

    let key = Key::new();
    let phones = place.path("devices.json");
    let known = json!({
        "device_id": "dev_0", "name": "Pixel 9", "pin": key.pin,
        "paired_at": 0, "last_seen_at": 0, "removed_at": null,
    });
    fs::write(
        &phones,
        json!({"version": 1, "devices": [known]}).to_string(),
    )
    .unwrap();
    let secrets = Arc::new(MemorySecrets::default());
    let clock = WallClock::default();
    let devices = Devices::open(&phones, secrets.clone(), clock.clone()).unwrap();

    // What the shell does.
    let access = Arc::new(PhoneAccess::new(
        Arc::clone(&library),
        Arc::<Names>::default(),
        Arc::<Inspector>::default(),
    ));
    let computer = Computer {
        name: "Study desk".into(),
        library_id: access.library_id().into(),
        ..Computer::default()
    };
    let folder = library.root().join(".phone");
    let routes = LibraryRoutes::open(access, folder, clock).await.unwrap();
    let link = Link::open(&*secrets, Arc::new(devices), computer, Arc::new(routes)).unwrap();

    let (stream, other_end) = duplex(64 * 1024);
    tokio::spawn(async move { link.serve(other_end, Transport::Usb).await });
    let mut phone = Phone {
        session: Session::open(stream, &Dial::with(&key)).await.unwrap(),
        heard: String::new(),
    };

    let listing = phone.library().await;
    assert_eq!(listing["jobs"].as_array().unwrap().len(), 2);
    let analysis = &job(&listing, &old)["artifacts"][0];
    assert_eq!(analysis["name"], "analysis");
    let path = analysis["url"].as_str().unwrap().replace("/api/phone/", "");
    let received = phone.ask("GET", &path, b"").await;
    assert_eq!(received.status, 200);
    assert_eq!(analysis["bytes"], received.body.len());
    let tag = format!("\"{}\"", analysis["sha256"].as_str().unwrap());
    assert_eq!(received.header("etag"), Some(&*tag));
    assert_eq!(job(&listing, &failed)["status"], "error");

    // A file of the phone, up to its analysis.
    let declaration = json!({
        "client_request_id": KEY,
        "file_name": "VID_0001.mp4",
        "bytes": FILE.len(),
        "sha256": SHA256,
    });
    let declaration = declaration.to_string();
    let open = phone.ask("POST", "uploads", declaration.as_bytes()).await;
    assert_eq!(open.status, 201, "{open:?}");
    let sent = phone.ask("PUT", &format!("uploads/{KEY}"), FILE).await;
    assert_eq!(sent.status, 201, "{sent:?}");
    let id = sent.json()["job"]["id"].as_str().unwrap().parse().unwrap();
    finished(&library, &id);
    let listing = phone.library().await;
    let job = job(&listing, &id);
    assert_eq!(job["status"], "done");
    assert_eq!(job["media"]["codec"], "h264");
    let original = phone
        .ask("GET", &format!("jobs/{id}/artifacts/original"), b"")
        .await;
    assert_eq!(&*original.body, FILE);

    for path in ["health", "hello", "reference", "jobs/nothing", "nothing"] {
        phone.ask("GET", path, b"").await;
    }
    let heard = phone.heard.to_lowercase().replace("\\\\", "\\");
    let folder = place.root().display().to_string().to_lowercase();
    assert!(!heard.contains(&folder));
    let folder = place.path("").display().to_string().to_lowercase();
    assert!(!heard.contains(folder.trim_end_matches(['/', '\\'])));
    for name in ["USERNAME", "USER"] {
        // A short name may be a part of any word.
        if let Ok(name) = std::env::var(name).map(|name| name.to_lowercase())
            && name.len() > 4
        {
            assert!(!heard.contains(&name));
        }
    }
}
