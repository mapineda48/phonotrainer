//! What the shell and the transports use: the phones, and a session on each stream they bring.

use std::{
    fmt,
    future::Future,
    mem,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError, RwLock, Weak},
};

use hyper::{Method, Request, StatusCode, body::Incoming};
use serde::Serialize;
use serde_json::{Map, Value};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::watch,
    task::spawn_blocking,
    time::Instant,
};

use crate::{
    answer::{Answer, Refusal, empty, json},
    devices::{DeviceId, Devices, DevicesError, Standing},
    door::{Door, Guests},
    identity::{Identity, IdentityError},
    pairing::{self, Codes, Pairing},
    routes::leave,
    secrets::{CryptoFailed, SecretStore},
    session::{self, Order, SessionError, Transport},
    table::Table,
};

/// Of this document, and of the routes.
pub(crate) const PROTOCOL: u32 = 2;
pub(crate) const API_VERSION: u32 = 8;
const REQUESTS_AT_ONCE: u32 = 32;

/// What `hello` says of this computer besides who it is.
#[derive(Clone, Debug, Default)]
pub struct Computer {
    /// What the person calls it.
    pub name: String,
    pub library_id: String,
    /// `android/docs/server-contract.md`, 3.4: those that the [`Routes`] do not know. For the
    /// library they are `link_downloads`, `downloader` and `dialogue_separation`.
    pub capabilities: Map<String, Value>,
    /// Where a phone finds this computer when it is away. Nothing while that is off.
    pub remote: Option<Remote>,
}

/// `docs/phone-link.md`, 7.2.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Remote {
    /// A name of the web, without scheme or port.
    pub host: String,
}

impl Computer {
    pub(crate) fn capabilities_with(&self, others: Map<String, Value>) -> Map<String, Value> {
        let mut capabilities = self.capabilities.clone();
        capabilities.extend(others);
        capabilities
    }
}

/// Who answers. It goes with each request, for the routes that say it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Host {
    pub(crate) computer_id: String,
    pub(crate) computer: Computer,
}

/// Who makes a request. The session proved it, so there is nothing else to check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub device_id: DeviceId,
    pub name: String,
    pub transport: Transport,
}

/// Everything under `/api/phone/` that is not about the session itself. Only a phone that is
/// paired gets here. When the connection ends, the future is dropped.
pub trait Routes: Send + Sync {
    fn answer(
        &self,
        caller: Caller,
        request: Request<Incoming>,
    ) -> Pin<Box<dyn Future<Output = Answer> + Send + '_>>;

    /// What they can do, for `hello`. It goes over what [`Computer::capabilities`] says.
    fn capabilities(&self) -> Pin<Box<dyn Future<Output = Map<String, Value>> + Send + '_>> {
        Box::pin(async { Map::new() })
    }
}

/// Why the link is off.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("the encryption cannot be used")]
    Tls(#[from] rustls::Error),
}

/// Opens no socket: whoever uses it brings the streams. Copies are the same link.
#[derive(Clone)]
pub struct Link {
    shared: Arc<Shared>,
}

pub(crate) struct Shared {
    pub(crate) identity: Identity,
    pub(crate) devices: Arc<Devices>,
    pub(crate) door: Door,
    table: Arc<Table>,
    computer: RwLock<Computer>,
    routes: Arc<dyn Routes>,
    /// The last one.
    pairing: Mutex<Weak<pairing::Shared>>,
}

impl fmt::Debug for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Link")
            .field("identity", &self.shared.identity)
            .finish_non_exhaustive()
    }
}

impl Link {
    /// Makes the identity of this computer if it has none, for which it waits for the credential
    /// store.
    pub fn open(
        secrets: &dyn SecretStore,
        devices: Arc<Devices>,
        computer: Computer,
        routes: Arc<dyn Routes>,
    ) -> Result<Self, LinkError> {
        let identity = Identity::load_or_create(secrets)?;
        Ok(Self {
            shared: Arc::new(Shared {
                door: Door::new(&identity, &devices)?,
                identity,
                devices,
                table: Arc::default(),
                computer: RwLock::new(computer),
                routes,
                pairing: Mutex::default(),
            }),
        })
    }

    /// From the next `hello` on.
    pub fn describe(&self, computer: Computer) {
        *self
            .shared
            .computer
            .write()
            .unwrap_or_else(PoisonError::into_inner) = computer;
    }

    /// Over what a phone is connected now.
    pub fn transport(&self, id: &DeviceId) -> Option<Transport> {
        self.shared.table.transport(id)
    }

    /// Whether to look for a phone over this transport: not while it has a session as good.
    pub fn wants(&self, id: &DeviceId, transport: Transport) -> bool {
        self.shared.table.wants(id, transport)
    }

    /// Told whenever [`Link::transport`] may be another one.
    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.shared.table.changes()
    }

    pub(crate) fn devices(&self) -> &Arc<Devices> {
        &self.shared.devices
    }

    /// Its session closes at once, and from now on it only hears that it was removed. It waits
    /// for the disk.
    pub fn remove(&self, id: &DeviceId) -> Result<(), DevicesError> {
        let removed = self.shared.devices.remove(id);
        self.shared.table.order(id, Order::Close);
        removed
    }

    /// Draws a code to pair a phone with. The one before, if any, is cancelled.
    pub fn pair(&self) -> Result<(Codes, Pairing), CryptoFailed> {
        let (codes, pairing) = Pairing::new(Arc::clone(&self.shared))?;
        let next = Arc::downgrade(pairing.shared());
        let mut last = self
            .shared
            .pairing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(before) = mem::replace(&mut *last, next).upgrade() {
            before.cancel();
        }
        Ok((codes, pairing))
    }

    /// The session of a paired phone over a stream, whoever opened it, until it ends.
    pub async fn serve<S>(&self, stream: S, transport: Transport) -> Result<(), SessionError>
    where
        S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        let shared = &self.shared;
        let (stream, pin) = shared.door.open(stream, Guests::Known).await?;
        let (phone, standing) = shared
            .devices
            .recognize(&pin)
            .ok_or(SessionError::Stranger)?;
        let caller = Caller {
            device_id: phone.device_id,
            name: phone.name,
            transport,
        };
        let device_id = caller.device_id.clone();
        let seat = shared.table.enter(&device_id, transport).await?;
        if standing == Standing::Paired {
            shared.seen(&device_id).await;
        }
        let since = Instant::now();
        tracing::info!(
            device = device_id.short(),
            ?transport,
            ?standing,
            "a phone is connected"
        );
        let (heard, orders) = (Arc::clone(&seat.heard), seat.orders.clone());
        let ended = session::serve(stream, REQUESTS_AT_ONCE, heard, orders, |request| {
            Arc::clone(shared).answer(caller.clone(), request)
        })
        .await;
        let seconds = since.elapsed().as_secs();
        let lost = ended.is_err();
        tracing::info!(
            device = device_id.short(),
            ?transport,
            seconds,
            lost,
            "a phone left"
        );
        if standing == Standing::Paired {
            shared.seen(&device_id).await;
        }
        ended
    }
}

impl Shared {
    pub(crate) fn computer(&self) -> Computer {
        self.computer
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    async fn answer(self: Arc<Self>, caller: Caller, mut request: Request<Incoming>) -> Answer {
        // Asked each time: it can be removed while it is connected.
        if self.devices.standing(&caller.device_id) != Some(Standing::Paired) {
            leave(request.into_body());
            return Refusal::DeviceRevoked.into();
        }
        match (request.method(), request.uri().path()) {
            (&Method::GET, "/api/phone/hello") => self.hello(&caller).await,
            (&Method::DELETE, "/api/phone/devices/self") => self.forget(caller.device_id).await,
            _ => {
                request.extensions_mut().insert(Host {
                    computer_id: self.identity.computer_id(),
                    computer: self.computer(),
                });
                self.routes.answer(caller, request).await
            }
        }
    }

    async fn hello(&self, caller: &Caller) -> Answer {
        #[derive(Serialize)]
        struct Hello<'a> {
            protocol: u32,
            api_version: u32,
            computer_id: String,
            library_id: &'a str,
            device_id: &'a DeviceId,
            name: &'a str,
            transport: Transport,
            #[serde(skip_serializing_if = "Option::is_none")]
            remote: Option<&'a Remote>,
            capabilities: Map<String, Value>,
        }
        let of_the_routes = self.routes.capabilities().await;
        let computer = self.computer();
        json(
            StatusCode::OK,
            &Hello {
                protocol: PROTOCOL,
                api_version: API_VERSION,
                computer_id: self.identity.computer_id(),
                library_id: &computer.library_id,
                device_id: &caller.device_id,
                name: &computer.name,
                transport: caller.transport,
                remote: computer.remote.as_ref(),
                capabilities: computer.capabilities_with(of_the_routes),
            },
        )
    }

    /// The phone forgets this computer.
    async fn forget(self: Arc<Self>, device_id: DeviceId) -> Answer {
        let shared = Arc::clone(&self);
        let id = device_id.clone();
        let forgotten = spawn_blocking(move || shared.devices.forget(&id)).await;
        self.table.order(&device_id, Order::Finish);
        match forgotten {
            Ok(Ok(())) => empty(StatusCode::NO_CONTENT),
            _ => Refusal::ServerError.into(),
        }
    }

    async fn seen(self: &Arc<Self>, device_id: &DeviceId) {
        let shared = Arc::clone(self);
        let id = device_id.clone();
        if let Ok(Err(error)) = spawn_blocking(move || shared.devices.seen(&id)).await {
            tracing::warn!(%error, "when a phone was seen could not be written");
        }
    }
}
