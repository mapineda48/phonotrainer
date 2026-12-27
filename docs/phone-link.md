# The phone link

How the Android client talks to the desktop application. This is a design and a work plan. Built so far:
the computer's side but for its page in the window (D1 to D5, D7), and on the phone the session, the
door and pairing with a typed code (A1, most of A2, A4 and A5).

Every fact about a price, a limit or a version was read on 2026-12-24 and carries a number that
points to [Sources](#14-sources). What could not be confirmed is in
[section 13](#13-what-could-not-be-verified). It was written without a phone: what a real one
has shown since is in [section 5.3](#53-the-first-experiment), with what is left to try.

## 1. Recommendation

**One link, three transports.** The phone and the computer pair once, in person. From then on each
one recognizes the other by its key, and they open one encrypted session that is the same over any
transport. A transport carries bytes, is never trusted, and the application protocol does not know
which one is in use.

| | Choice |
|---|---|
| Session | TLS 1.3 with a key pair on each side, both pinned; HTTP/2 inside; the existing `/api/phone/` routes on top |
| Pairing | A QR code on the computer (or 16 typed characters), then the same six digits on both screens and one click |
| Direction | **The computer never listens.** It dials the phone over USB and Wi-Fi, and dials out to ngrok |
| USB (main) | **USB tethering**, seen by the computer as a network adapter |
| Wi-Fi | The computer sends a small authenticated broadcast; only a paired phone recognizes it and answers |
| Away from home | ngrok, free plan, one WebSocket that carries the same TLS session. ngrok sees ciphertext |
| Order | USB, then Wi-Fi, then ngrok. One session per phone; a better transport replaces a worse one |
| Switches | One per transport, all off until a phone is paired |

**None of the USB options is comfortable on Windows** in the sense of "plug in, confirm, done".
Android Open Accessory is the one made for this, and Windows has no driver for it: we would have to
buy a certificate and sign one. adb needs USB debugging left on. Tethering needs no driver and no
debugging, but the person turns on "USB tethering" on the phone at each connection, and while it is
on the computer may use the phone's mobile data. It is the least bad of the three, and it has a
large advantage for us: it is a network, so USB and Wi-Fi share almost all their code.

The strongest reasons against this recommendation:

1. **The main transport depends on a switch we cannot press.** An application cannot turn tethering
   on [17], so "plug in and it syncs" is really "plug in, swipe down, tap, and it syncs". If the
   owner finds that tap too much, Wi-Fi becomes the main way in practice.
2. **Since the computer never listens, the phone cannot call it.** The phone opens a door for a few
   seconds and waits for the computer to knock. Background synchronization depends on two timers
   meeting, and a phone cannot tell "the computer is off" from "it has not knocked yet".

## 2. The transports compared

| | USB tethering | Wi-Fi | ngrok |
|---|---|---|---|
| The person does, each time | Plug in, turn on "USB tethering" | Nothing | Nothing |
| The person does, once | Confirm on the phone | Allow the network | Account, token, turn it on |
| Installs on Windows | Nothing, on Windows 11 [1] | Nothing | Nothing |
| Works with no network at all | Expected; to be tried | No | No |
| Who can see the bytes | Whoever holds the cable | Everyone on the network | ngrok and the path to it |
| What they learn | Nothing about the content | That some program broadcasts on a port | When, how much, both addresses |
| Speed | To be measured | The network's | The slower of the two connections |
| Costs | Nothing | Nothing | Nothing up to 1 GB a month |

## 3. The session

### 3.1 Why TLS 1.3 with pinned keys

| | TLS 1.3, both sides pinned | Noise (`snow`) | Signed requests over HTTP (today) |
|---|---|---|---|
| Encrypts | Yes | Yes | No |
| New cryptography code on the phone | None: the platform's TLS | A library, and framing of our own | None |
| OkHttp and Retrofit stay | Yes, through a socket factory | No: HTTP has to be carried by hand | Yes |
| Private key in the phone's secure hardware | Yes, on every version we support | Only from Android 12: key agreement needs API 31 [22] | No |
| Several requests at once | HTTP/2 | We write it | Several connections |

Android 10 is our minimum, and the first version with TLS 1.3 on by default [25]. The Keystore signs
with EC P-256 there, and the key never enters the
application's process [21]. That is what TLS client authentication needs.

**This was tried, on loopback only.** A throwaway Rust server (rustls 0.23.49, tokio-rustls 0.26.6,
hyper 1.13.1) dialed a throwaway JVM program (OkHttp 5.5.0) and then acted as TLS and HTTP/2
server on the connection the *other* side had accepted. OkHttp got a `Socket` that is only two
streams. Results, both with the JDK's TLS and with Conscrypt 2.6.2, the library behind Android's:

- TLS 1.3, `h2`, each side recognizing the other's P-256 key by its fingerprint.
- An event stream, a 100 MiB download and an 8 MiB upload at the same time on **one** connection;
  the events, due every 50 ms, never came more than 76 ms apart.
- Refused, as they must be: a phone that is not paired, a phone with no key, a computer that is not
  the paired one.
- In the first two refusals the phone only sees "connection aborted", not the reason. That is why
  revoking works as described in 3.6.

It does not prove anything about Android itself: the Keystore, its certificates and a real network
are left to packages A1 and X1.

### 3.2 Parameters

Both implementations must agree on all of these.

| | Value |
|---|---|
| Version | TLS 1.3 only. No session tickets, no early data |
| Roles | The **phone** is TLS client and HTTP client; the **computer** is TLS server and HTTP server, whoever opened the transport |
| Keys | EC P-256, one on the computer, one on the phone **per paired computer** |
| Certificates | Self-signed X.509 **v3**. Names, dates and issuer are ignored; the subject is `CN=device` |
| Pin | SHA-256 of the certificate's SubjectPublicKeyInfo, 32 bytes. The only thing compared |
| Client certificate | Required |
| ALPN | `h2`, required |
| Server name | `computer.invalid`, always, so that it tells an observer nothing |
| Key exchange | X25519MLKEM768, X25519 or P-256. The computer does not offer P-384: Android 16 lists it but sends a share for X25519 only, and rustls 0.23 prefers P-384 whatever the order of its own list, so every handshake would cost one more round trip (HelloRetryRequest) |
| Handshake limit | 10 s. At most 4 unfinished handshakes at once; more are closed |

- `computer.invalid` never reaches a resolver: the client's `Dns` answers a fixed loopback address
  and its `SocketFactory` returns the transport's stream.
- The trust manager on the phone and the client verifier on the computer compare the pin and then
  let the library check the handshake signature. Neither falls back to a certificate authority.
- A socket factory hands out one stream. The first request of a session is therefore `hello`, alone;
  the rest wait for it. Without that, OkHttp may ask for a second stream before it knows that the
  first one speaks HTTP/2.
- The provider for rustls is `aws-lc-rs`. Since 0.23.48 rustls marks its `ring` provider as
  deprecated, "no support for post-quantum algorithms" (read in the source of the crate).

### 3.3 The session, step by step

```
Computer (TLS server, HTTP server)                       Phone (TLS client, HTTP client)

  finds the phone (USB 5.2, Wi-Fi 6.1)
  or is reached through ngrok (7.2)
             <=========== a stream of bytes, either side opened it ===========>
                                                  <----  ClientHello (h2, computer.invalid)
  ServerHello, certificate, signature  ---->
                                                         pin = the computer expected here?
                                                         no: closes, says nothing more
                                                  <----  certificate, signature
  pin = a paired phone?
  no: closes
                                                  <----  GET /api/phone/hello
  200 { protocol, api_version, computer_id,
        library_id, device_id, name,
        transport, capabilities,
        remote (7.2) }  ---->
                                                         computer_id = the paired one?
                                                         over USB: confirmed for this computer? (5.4)
                                                  <----  GET /api/phone/events   (stays open)
  {"type":"hello"...}
  {"type":"snapshot"...}
  {"type":"job"...} ...  ---->
                                                  <----  library, artifacts, uploads, orders
```

- `transport` is `usb`, `wifi` or `remote`. It is there for the screen and for the rule about
  large files; nothing else may depend on it.
- Both sides send an HTTP/2 PING every 5 s and give the session up after 5 s without an answer. A
  pulled cable is therefore noticed in 10 s at most, and at once if the system reports it.
- The PINGs are not enough by themselves: they begin with HTTP/2, not with TLS, and their failure
  waits behind whatever is being written. So the computer also ends a session from which nothing has
  arrived in 10 s, counted from the end of the handshake. The phone waits 15 s for `hello`, because the
  computer may take 10 to learn that the session before was dead (3.5, rule 4).

### 3.4 What changes in the application protocol

The routes, shapes, error codes and limits of `android/docs/server-contract.md` stay. These change:

| Today | With the link | Why |
|---|---|---|
| `Authorization: PT1 …` on every request, clock offset, nonces | Removed | The session already says which phone it is, and cannot be replayed |
| The job channel is a WebSocket | `GET /api/phone/events` answers `application/x-ndjson`: the same messages, one per line, and `{"type":"alive"}` every 15 s | OkHttp opens WebSockets over HTTP/1.1 only [26], and one session means one connection |
| `POST /api/phone/pair`, six digits | The two routes of 4.2 | |
| Discovery: the phone asks, the computer answers | The other way round (6.1) | |
| Host and address rules (4.4), approved senders | Removed, except the approved networks | The computer no longer listens |
| `api_version` 6 and 7 | 8 | |
| A refused body: the connection is closed | What is left of a body is read and thrown away after the answer, up to 8 MiB and for 2 minutes. Of a larger one, the answer goes out whole and then the stream is reset with `NO_ERROR` | For OkHttp a reset ends the session for new requests. That costs less than receiving 2 GiB for nothing, and more than a piece of 8 MiB |
| `416` with no code (6.4.4) | `range_not_satisfiable`, with `Content-Range: bytes */<size>` | Every refusal has a code |
| One event channel too many: the upgrade is refused | `429 rate_limited` with `Retry-After` | There is no upgrade |
| `<job>/phone/checksums.json`, `<workspace>/.phone-uploads/` | One `checksums.json` and one `uploads/` in a folder of the link inside the library | The link does not know the folders of the jobs |

### 3.5 One session at a time, and changing transport

The rank is USB, Wi-Fi, ngrok. The computer keeps one current session per phone.

1. The computer looks for a phone only on transports that are **better** than its current session.
   The phone dials ngrok only when it has had no session for 15 s.
2. A new session on a better transport becomes the current one. The old one gets an HTTP/2 GOAWAY,
   has 10 s to finish short requests, and is closed.
3. A new session on the same transport replaces the old one: the old one is almost certainly dead.
4. A new session on a worse transport is closed, unless the current one fails a PING at that moment.

**When the cable is pulled**, nothing special happens; the next session goes on from where it was:

- **Downloads** ask for `Range: bytes=<have>-` with `If-Range: "<sha256>"`, and the finished file is
  checked against its SHA-256. The phone already works this way.
- **Uploads** ask how much arrived (`GET /api/phone/uploads/{key}`) and send the rest in pieces of
  8 MiB. The contract already defines this for API 7.
- **Orders** (analyze a link, run again, delete) carry the `client_request_id` they had. The same id
  twice makes one job.
- **Events** start again with a snapshot.

A large original (65 MB in the contract's example) that was on its way over USB is not continued
over ngrok unless the person asks for it: see 7.3.

### 3.6 Revoking, losing, changing

| | What happens |
|---|---|
| Several phones | Each has its own key, its own discovery key and its own entry in the list |
| **Remove a phone** on the computer | Its session closes at once. The entry stays 90 days marked as removed: the computer still calls that phone, and every route answers `403 device_revoked`, so it can tell its owner instead of waiting forever |
| Forget the computer on the phone | `DELETE /api/phone/devices/self` if there is a session; the phone deletes its key either way |
| Lost or stolen phone | Remove it on the computer. Nothing else has to change |
| Lost computer, or a new one | New identity, so phones pair again. The phone keeps its copies if `library_id` is the same (the library was moved) |
| The address changes | Nothing. No address is stored, except the ngrok domain, which is sent again in `hello` |
| **Phones paired with the Python application** | They pair again. Their shared key crossed the network unencrypted when they paired, so it must not vouch for a new one. Their copies stay, if the library is the same one |

### 3.7 Where the keys live

| Secret | Where | What that is worth |
|---|---|---|
| The phone's private key | Android Keystore, EC P-256, signing only, digests `SHA-256` and `NONE` | It cannot be copied out of the phone, even by our own process [21]. `NONE` is required: Conscrypt hashes first and asks for `NONEwithECDSA` [23] |
| The computer's private key | Windows Credential Manager; Secret Service on Linux | Any program of the same user can read it. See the threat model |
| The ngrok token | The same store | The same |
| Phones: name, pin, discovery key, dates | `devices.json` in the local configuration folder; the discovery keys in the store above | The pins are public |

Crates: `keyring-core` 1.1.0 with `windows-native-keyring-store` 1.1.0 and
`zbus-secret-service-keyring-store` 2.0.0, all MIT or Apache-2.0 [24]. On a Linux desktop with no
Secret Service the link stays off and says why; it never writes a secret to a plain file.

StrongBox is not used: Android's own guide calls it slower and unnecessary for most
applications [21]. A key kept in the computer's TPM is possible later through `rustls-cng`.

### 3.8 What the keys prove, and what they do not

They prove that the other side is **the same installation that was paired**. They do not prove that
its program is genuine: a modified copy of the application, paired by its owner, has a key as good
as any. Nothing on the desktop can prove that. The person proves it at pairing, by having opened
both applications themself.

## 4. Pairing

### 4.1 How a person can be sure that these two devices are the ones pairing

A cable does not show it: a hub, a second phone or tethering put several devices behind one plug.
Nor does "same Wi-Fi". So the ceremony is **the same over USB and Wi-Fi**, and rests on what the
person sees:

1. The phone reads a code **from the screen in front of it**. This tells the phone which computer
   it is, and no one on the network can take part in it.
2. Both screens then show the **same six digits**, and the person confirms on the computer, next to
   the name of the phone. This tells the computer which phone it is, even if somebody photographed
   the code and was faster.
3. If the code was **typed**, the person confirms on the phone too. The QR code carries the key of the
   computer and a typed code does not: somebody who photographed it can answer the phone with a valid
   proof, while the computer on the desk sees nothing. Its screen, still without digits, is what
   gives them away.

Pairing works over USB and Wi-Fi, never through ngrok: whoever pairs has to be there. While its window
is open the computer looks for the phone over USB and on the current network; if that network is not
an approved one (6.3), the window asks first.

### 4.2 The ceremony, step by step

Notation: `|` joins bytes; `HMAC` is HMAC-SHA256; `HKDF(info)` is HKDF-SHA256 with `S` as input, an
empty salt and 32 bytes of output. Texts are ASCII without a terminator. `pin_c` and `pin_p` are the
pins of the computer and the phone. In JSON, byte strings are unpadded base64url.

`S` is 10 random bytes. It lasts 2 minutes, works once, and admits 5 starts (`/pair/start`), whether
or not they go on. A connection can start once.

- **QR code**: `PT2:` + base32 (RFC 4648, no padding) of `0x01 | S | pin_c`: 73 characters.
- **Typed code**, for a phone without a working camera: base32 of `S`, `ABCD-EFGH-IJKL-MNOP`.

```
seal_p = SHA-256("pt2/pair/nonce" | nonce_p)                          nonces: 16 random bytes
T      = "pt2-pair" | 0x01 | pin_c | pin_p | seal_p | nonce_c
Kproof = HKDF("pt2/pair/proof")        Kprobe = HKDF("pt2/pair/probe")

Computer                                                 Phone

"Connect a phone": draws S,
shows the QR code and the typed code
                                                         reads or receives the code
                                                         creates its key for this computer
                                                         listens (5.2, 6.1)
probe signed with Kprobe  ---->
                                                  <----  here, signed with Kprobe
dials; TLS 1.3 as in 3.2, except that
it accepts a key it does not know, for
the two routes below and nothing else
                                                         QR: the pin must be pin_c, or it closes
                                                         typed: goes on, still trusting nobody
                                                  <----  POST /api/phone/pair/start
                                                         { "protocol": 2, "seal": seal_p }
{ "nonce": nonce_c,
  "proof": HMAC(Kproof, "c" | T) }  ---->
                                                         wrong proof: closes, says so
                                                         shows the six digits; typed: asks "Does
                                                         the computer show 482 913?"
                                                  <----  POST /api/phone/pair/finish
                                                         { "nonce": nonce_p,
                                                           "proof": HMAC(Kproof, "p" | T | nonce_p),
                                                           "name": "…" }
wrong nonce or proof: 403 code_invalid
right ones: S is destroyed
shows the name and the six digits:
"Does your phone show 482 913?"
the person confirms (60 s at most)
stores the phone
{ "device_id", "computer_id",
  "library_id", "name",
  "discovery_key": 32 random bytes }  ---->
                                                         typed: waits for the yes (60 s at most);
                                                         without it, closes and keeps nothing
                                                         stores the computer
closes; the next connection is an
ordinary session
```

Six digits: the first 4 bytes of `HMAC(Kproof, "n" | T | nonce_p)` as a big-endian number, modulo
1,000,000, with leading zeros.

`tools/link/vectors.py` computes all of this a third time, with Python's standard library, and writes
`crates/link/tests/vectors.json`. The computer and the phone are both tested against that file.

- Both sides take `pin_c` and `pin_p` from the certificates **of this very connection**. A machine
  in the middle has other certificates, so its `T` is different and the proofs fail.
- With the typed code the phone does not know the pin beforehand; the computer's proof is what
  vouches for it. `S` has 80 bits because in that case somebody in the middle receives a proof that
  they could attack at leisure. Six digits would fall at once; 80 bits do not.
- **Why the phone seals its nonce** and shows it only at the end: with the typed code, somebody who
  photographed `S` *and* sits in the middle can give valid proofs to both sides. Only the digits
  give them away, and digits are few: if they saw `nonce_p` before choosing the nonce they send to the
  phone, they would try a million of them until both screens showed the same number. Sealed, each side
  has to choose blindly. The limit of 5 starts closes the other half: starting again and again with
  the computer until its digits happen to match. What is left is 5 chances in a million **each time
  the phone opens its seal**, so it does that once: after sending `/pair/finish`, whatever the answer,
  that phone needs another code. Before that it may try again with the same one.
- **The name of the phone** is chosen by whoever is at the other end, after knowing the digits, and it is
  shown next to them. It has at most 60 characters, nothing invisible, and never six digits: a name
  with six or more loses them all. A name that is left empty is refused, so the phone sends its model
  when its name is only digits.
- If somebody else used a photographed code first, the computer shows their name and digits while
  the owner's phone says "This code was already used" and shows none. The owner cancels.
- A phone that is stored but never opens an ordinary session within 10 minutes is removed.
- Nothing here is new cryptography: TLS, HKDF and HMAC, with the keys of the channel included in
  what is proved. Even so, D3 must get a review by someone who did not write it.

The camera: CameraX and ZXing 3.6.0 (Apache-2.0) inside our own screen. Not Google's code scanner,
which is not free software, and not a link that the system camera opens, which another application
could take.

## 5. USB

### 5.1 The options

| | Accessory mode (AOA) | adb | **USB tethering** | "File transfer" (MTP) |
|---|---|---|---|---|
| On the phone, once | Accept our application for this accessory | Developer options, USB debugging, accept the computer's key | Nothing | Nothing |
| On the phone, each time | Unlock | Nothing | Turn on "USB tethering" (or see 5.2) | Choose "File transfer" |
| On Windows | **A driver of our own**, or the person replaces drivers with a tool | The maker's driver, officially [9] | Nothing: Windows 11 has both drivers [1] | Nothing |
| On Linux | A udev rule | A udev rule | Nothing | Nothing |
| Depends on | Android 3.1 and later [6]; whether the maker's driver on Windows gets in the way | Any version | The maker and the carrier allowing tethering; which of two protocols the phone uses | The maker |
| Is it a stream of bytes? | Yes | Yes | Yes, it is a network | **No**: files |
| Charges | Yes | Yes | Yes | Yes |
| On unplugging | The stream ends | The stream ends | The adapter disappears | The copy fails |
| Exposes | Nothing | **A shell on the phone** to any program that can use the computer's adb key | The phone's mobile data to the computer | Shared storage |
| Library, license | `nusb` 0.2.10, MIT or Apache-2.0 [24] | `adb_client` 4.0.1, MIT [24], or Google's binaries | None | Windows' own interface |

**Accessory mode does not work on Windows without a driver of ours.** `nusb`, like every library of
its kind, needs WinUSB behind the device [10]. Windows loads WinUSB by itself only if the device
asks for it, and otherwise needs a signed driver package [2]. The accessory function of Android's
kernel does not ask: its source has no such descriptor [7]. Signing needs a developer account with
an EV certificate [3]. scrcpy, which uses this protocol, sends its Windows users to replace drivers
by hand [8], and Google's own Android Auto test tool warns that it "might require installation of
the WinUSB driver" and "might interfere with the ADB connection" [11]. Samsung's driver package
adds a complication: it claims the accessory-with-adb identity (`18D1:2D01`) for itself, and has no
entry for the accessory's own interface (read in the INF files of version 2.21.4).

**adb gives away too much.** It is a Unix shell on the phone [12], and it installs applications. The
phone asks once whether to trust the computer's key; from then on every program that can use that
key has the same power, with or without us. Samsung's Auto Blocker, on by default on phones released
with One UI 6.1.1, also "blocks commands by USB cable" [13]; its page does not name adb, but that is
the likely meaning. We use adb for development and for tests with the emulator, never as something
we ask of a user.

**MTP** needs no driver, but it moves files, not bytes in both directions. The session would have to
become a mailbox with a second protocol, which contradicts "the same session over any transport".

**So: tethering now.** If the experiment fails, or the tap turns out to be a nuisance, Wi-Fi is the
way that needs nothing from anybody, and the accessory driver is a decision for the owner: a
certificate, an account, and a driver to maintain. On Linux, accessory mode would need only a udev
rule; it is not worth having two USB paths for that alone.

### 5.2 How it works

1. The person connects the cable and turns on **USB tethering** [15]. The phone's application has a
   button that opens that settings page (`android.settings.TETHER_SETTINGS`, not a public constant,
   so it falls back to the general network settings).
2. The computer sees a new network adapter whose parent is a USB device. It does not go by its name.
   It sends the probe of 6.1 to that adapter's **gateway**, which is the phone, once a second for
   30 s and then every 5 s.
3. A USB network card that is not a phone does not answer. Asking costs nothing and reveals nothing.
   A phone that refuses the call, or leaves within 10 s, is called again after 2 s, 4 s and so on, up
   to a minute, until something changes.
4. From the phone's answer on, everything is as over Wi-Fi: the computer dials, the phone accepts.

**When the adapter does not appear.** The first time that a real phone was connected to Windows 11, the
driver was installed and the device worked, the phone said that it was sharing its network, and the
adapter stayed "Not Present". Turning tethering off and on fixed it. Windows tells any program that a
USB network device is started and that it has no adapter, so after 10 s the window asks the person to
do that. Only a device that declares one of the network protocols of USB itself (RNDIS, or CDC with
Ethernet or NCM) counts. On Linux this is not looked for.

**When Windows sees nothing.** Samsung blocks USB data, by default, when the cable goes in after a restart
or after the phone has been locked for an hour, and says "unlock your phone and reconnect the USB
device" [39]. For the computer that is the same as no phone. So what the window says while it sees none
is: unlock the phone, take the cable out and put it in again. We never ask to turn that protection off.

**The switch next to it is another one.** The same settings page has the Wi-Fi hotspot, which turns the
phone's Wi-Fi off and spends mobile data. The texts name "USB tethering" and say that it is not the
hotspot.

Why the computer dials: a new adapter is an unknown network to Windows, whose firewall blocks what
comes in and lets out what goes out [4]. Dialing needs no rule, no prompt and no administrator.

**To skip the tap**: Android's developer options have "Default USB configuration", whose choices
include USB tethering, applied "when another device is connected and your phone is unlocked" [18].
It needs developer options, **not** USB debugging. We mention it in the help as a choice for whoever
wants it, with its side effect: it also applies to any other computer.

**The computer may use the phone's mobile data.** With tethering on, the phone offers its internet
connection. We cannot change the computer's routes without being administrator. What we do:

- The phone shows a notice when a USB session is open and its own connection is mobile data: "This
  computer may be using your mobile data. Turn on Wi-Fi, or turn mobile data off."
- The computer shows one when its default route goes through that adapter.
- Tethering works with mobile data off, and the first-use screen says so.

### 5.3 The first experiment

**X1. Half a day, with the real phone, before writing any USB code.** It needs a throwaway
application on the phone that listens on TCP and UDP and writes down what it sees, and a throwaway
Rust program that dials it. Everything on Windows 11 with **USB debugging off**, except where noted.

| # | Try | Write down | It decides |
|---|---|---|---|
| 1 | Turn on USB tethering | Whether Windows installs anything or asks anything; which driver it uses (RNDIS or NCM); seconds until there is an address | Whether tethering is acceptable |
| 2 | Dial the phone's listener at the gateway address, and send it a UDP datagram | Whether both arrive, with the phone's application on screen and in the background | **Whether the design works at all** |
| 3 | The phone's address and interface name | Whether they change between connections; whether an application can tell a USB connection by the interface | How the phone labels the session |
| 4 | Look at the computer's routes before and after | Whether the internet of the computer goes through the phone, with the computer on Wi-Fi, on cable and on neither | The notices of 5.2 |
| 5 | Mobile data off; no SIM; airplane mode | Whether tethering can still be turned on | Whether we can recommend it without mobile data |
| 6 | Copy 500 MB each way, with real TLS | MB/s; battery and charging after 10 minutes | Whether USB is worth being the main way |
| 7 | Pull the cable in the middle; put it back | Seconds until each side notices; whether tethering stays on or has to be turned on again | The timers of 3.3; the honesty of "plug and sync" |
| 8 | Lock the phone, then connect | Whether data flows; whether Auto Blocker or USB protection interfere | The help text |
| 9 | "Default USB configuration" = tethering | Whether One UI has it and respects it | Whether 5.2's shortcut exists |
| 10 | A key from the Keystore in the TLS handshake | Whether rustls accepts the certificate that Android generates | A1: the pin and the certificate rules |
| 11 | Accessory mode: only list what Windows shows for the device, with debugging off and on. **Install and replace nothing** | Which identities and drivers appear | Whether to reopen the accessory option |

**Seen on 2026-12-27**, on a Samsung with Android 17 and Windows 11, with debugging off, and before that
on 2026-12-25 with it on:

| # | Result |
|---|---|
| 1 | RNDIS, with Windows' own driver and no question; an address after 4 to 5 s. **The first activation of each USB identity fails**, and the phone has one with debugging and another without: the driver is installed and the adapter disappears a second later. Off and on again fixes it (5.2) |
| 2 | **Passes**, TCP and UDP, on screen and behind with a foreground service. Behind without one, nothing: 0 of 29. During a scheduled task, nothing either: 0 of 19 (6.4) |
| 3 | `usb0` and the same address in two connections. An application can tell it is USB |
| 4 | With the computer on Wi-Fi it varies: its internet went through the phone one day and through the Wi-Fi the other, by the metric Windows gave the adapter. Without another network, through the phone. On cable: not tried |
| 5 | Without mobile data or Wi-Fi on the phone it can be turned on, and the link works. Airplane mode and no SIM: not tried |
| 6 | 500 MB each way: 42 MB/s from the phone, 35 MB/s to it, at USB 2 speed. The battery did not go down |
| 7 | The computer notices in 7.5 to 10 s, and so does the phone. **Tethering is off after connecting again** |
| 8 | Locking the phone with the link made changes nothing: 35 of 35, same speed. **Connecting it already locked, Windows sees no device at all** until it is unlocked (5.2). Tethering starts with Auto Blocker on; data with it on was not tried |
| 9 | The option exists. Whether it is respected: not seen yet |
| 10 | **Passes**, with the key in the phone's trusted environment |
| 11 | Nothing of the accessory mode appears, with debugging off or on |

**Decision**: 2 and 10 had to pass, and they do: USB is the main way, by tethering. Because of 7 the
screens say plainly that tethering has to be turned on each time (the USB function ends when the
cable does [19]). Because of 2, synchronizing over USB begins with the application on screen (6.4).

### 5.4 Confirming on the phone: once per computer

The first time a computer reaches the phone over USB, the phone asks: **"Synchronize with 'Study
desk' over USB?" — Synchronize / Not now**, with "Ask every time" as an option, off. Pairing over USB
counts as that answer, because its screen says so.

Why once and not each time:

- The key has already shown which computer it is. A question every time adds no security, and it
  teaches the person to accept without reading.
- The person has already made a gesture this time: turning tethering on.
- Background synchronization could not wait for an answer.

The phone enforces it by itself: it is the only side that makes requests, so without the answer it
sends none after `hello`. The answer is forgotten when the computer is forgotten or its key changes,
and can be withdrawn in the settings.

## 6. Wi-Fi

### 6.1 Discovery

The computer asks, and only its own phones understand the question. Over UDP, port 45317, the one the
phone's application already uses in the other direction. Numbers are big-endian.

```
Probe, computer to phone, 45 bytes
  "PTL1" | 0x01 | nonce (16) | seconds since 1970, UTC (8) | tag (16)
  tag = first 16 bytes of HMAC(key, everything before the tag)

Here, phone to the probe's address and port, 39 bytes
  "PTL1" | 0x02 | the probe's nonce (16) | TCP port (2) | tag (16)

key = the discovery_key of that pairing, or Kprobe while pairing
```

1. The computer sends one probe per paired phone without a session: to the broadcast address of each
   approved network, from that network's own address. Every 2 s for a minute after something changes
   (the network, the window coming forward), every 5 s afterwards.
2. The phone tries the keys of its computers. If none fits, if the time is more than an hour off, or
   if it has seen the nonce, it **says nothing**.
3. If one fits, it answers with the port where it is listening. Now it also knows which computer is
   about to call, and so which pin to demand.
   The computer takes **one answer to each probe**, the first that fits: a copy of it sent from another
   address is worth nothing.
4. The computer dials the address that answered. The phone accepts connections only from an address
   it has answered in the last 10 s, and starts TLS.

The tag is a filter, not the authentication. Whoever forged one would only get as far as a TLS
handshake they cannot complete. While pairing it is more than that: there the computer accepts keys it
does not know, so the tag is what keeps strangers from using up the five starts of a code. At most 8
connections are open for a pairing.

**What others on the network learn**: that a computer sends a small datagram on port 45317 every few
seconds, and that something answered. No name, no version, no identifier that repeats: the nonce
makes each datagram different. The one-hour limit keeps a recorded probe from being used later to
find out, somewhere else, whether that phone is there.

**Why not mDNS.** An advertisement is readable by everyone by design, and here only paired devices
have to find each other. mDNS would also be a new library on the computer. The existing application
chose the same.

### 6.2 The Windows firewall

- Windows blocks unsolicited inbound traffic by default, and asks when a program starts listening.
  Without administrator rights, **whatever the person answers creates a blocking rule** [4]. This is
  the main reason for the computer not to listen.
- Answers to one's own broadcast are let in by default [5]. Package D7b proves that no prompt appears.
- On Linux, common firewalls also let answers in; `ufw` may not recognize answers to a broadcast. If
  it does not, the application explains the rule instead of adding it.

### 6.3 Which networks

- Only **approved** ones. A network that Windows considers private is approved without asking:
  somebody already told Windows that they trust it. On any other, the application asks once: "Look
  for your phone on this network?" The person's answer always wins, and nothing is sent anywhere until
  a phone is paired.
- **How a network is recognized** another day: Windows gives a number to each one; on Linux it is the
  router's hardware address. What is written is an HMAC of it, with a key drawn for that file, so the
  file does not say which network it is. On Linux nobody is asked whether a network is private, so the
  person always is.
- **Only hardware counts**, with a gateway: not the adapters of virtual machines nor of VPN. A network
  that a phone shares over USB is not asked about either: it is a cable. The few USB network cards
  that declare the same protocols as a phone are used for this only where Windows says that the
  network is private.
- **Guest networks** often keep devices apart. Nothing is found, and the screen says that the network
  may be the reason and that USB works.
- **Public networks**: safe, since the session does not trust the network, but the broadcast would
  announce that the program is running. Hence the question.
- **Changing addresses**: no address is ever stored, so there is nothing to update.
- IPv4 only. Broadcast does not exist in IPv6, and no home network that lacks IPv4 is expected.

### 6.4 The phone

- It listens only while it has a paired computer, that transport is on, and either the application is
  on screen or one of its synchronization tasks is running. A background task listens for 20 s.
- **Over USB a scheduled task is not enough.** On the real phone nothing arrived while one was running,
  and Android starts the ones that ask for a network without a data cap only on Wi-Fi: tethering gives
  the phone no network. A foreground service does work, also with the phone locked. So a
  synchronization over USB begins with the application on screen and goes on behind in the foreground
  service it already has for that, with its notification. The task that was tried asked for no network;
  whether one that does is heard over Wi-Fi is still to be tried.
- It listens **on the addresses of Wi-Fi and of the USB network, never on mobile data**. On Wi-Fi one
  socket hears the probes on the broadcast address, and another, on the phone's address and the same
  port, answers: Android sends nothing from the first. Both are bound to that network, because mobile
  data may be the default one. On USB one socket does both and is bound to no network, because the
  routes of tethering serve no other. The TCP port is opened when a probe is answered, for that key
  and that address, and closes when the answer expires.
- While it listens it holds a `MulticastLock`, because the Wi-Fi chip otherwise filters packets not
  addressed to the phone [20]. This needs the ordinary permission `CHANGE_WIFI_MULTICAST_STATE`.
- **Android 17**: an application that targets it needs `ACCESS_LOCAL_NETWORK`, which the person
  grants, to accept or open connections on the local network and to send or receive broadcasts. One
  that targets Android 16 or earlier, like ours, gets it without asking, for the time being [16]. When
  the target goes up, the pairing screen asks for it and explains why. Android's page does not say
  whether the USB network counts as local; assume that it does.

## 7. ngrok

### 7.1 The options

| | **HTTPS endpoint + WebSocket** | TCP endpoint | TLS endpoint |
|---|---|---|---|
| Free plan | Yes, no card, one fixed domain, no hourly charge [30, 31] | Only with a card, and a random address [32] | No [33] |
| Fixed address | Included | 1 on Hobbyist, 10 USD a month or 96 a year; then 0.02 USD per active hour [30, 32] | The pages disagree on the plan [30, 33] |
| Extra layer for us | One WebSocket | None | None |
| ngrok reads | Method, path, header names, sizes; our TLS inside, as ciphertext | Addresses, times, sizes | The same |
| Warning page | Not for WebSockets, nor for programs that are not browsers [31] | – | – |

**The first.** It is the only one that is free, fixed and without a card, and it reuses the session
unchanged: ngrok ends its own TLS and finds ours inside.

The idea of ending TLS only at ngrok, without ours, is rejected: ngrok can read everything on an
HTTPS endpoint [34].

### 7.2 How it works

1. The person puts their token and their domain in the application and turns the transport on. The
   token goes to the credential store.
2. The computer dials out to ngrok, from inside our process, with the `ngrok` crate. **No port is
   opened on the computer**: the crate delivers each connection as a stream.
3. `hello` gives the phone the domain, inside a session over USB or Wi-Fi: `"remote": {"host":
   "example.ngrok.app"}`, which is not there while the transport is off. It is never typed on the
   phone.
4. Away from home, after 15 s without a session and with the application on screen, the phone opens
   `wss://<domain>/link`. Header `X-Link`: base64url of a probe as in 6.1, but with `0x03` in place
   of `0x01`, so that one heard on a Wi-Fi network does not serve here. The rules of 6.1 apply to it:
   an hour at most, and once. The computer answers `404` if it does not fit a paired phone.
5. Binary messages, joined, are the stream. TLS as in 3.2 starts on it. Any other path gets `404`.

**The crate**: `ngrok` 0.19.1 of 2026-11-13, MIT or Apache-2.0, compatible with our license, and
active [24, 35]. Two warnings:

- It is at 0.x and a rewrite of its interface is proposed [36]. All its use stays in one file.
- In 0.19.1 a connection that dies silently, for instance when the computer sleeps, is not noticed
  and **never reconnects**. It was fixed on 2026-12-17 and is not published yet [37]. D8 waits for
  that release, or restarts the connection when the computer wakes up and every time it goes a
  minute without a heartbeat.

### 7.3 Limits and costs

Free plan, per month [31]: 1 GB of data out, 20,000 HTTP requests, 5,000 TCP connections, 3 endpoints.
Going over stops the service until the first day of the next month [31]; nothing is charged.

**Estimate.** Twenty new analyses a month seen away from home, each of four minutes, plus ten
synchronizations a day:

| | Each | A month |
|---|---|---|
| Listing, 1.5 KB per analysis, 200 analyses | 0.3 MB | 90 MB |
| Documents (assumed: 0.5 MB compressed) | 0.5 MB | 10 MB |
| Audio as WAV, 16 kHz (8.3 MB in the contract's example) | 8 MB | 160 MB |
| **Total without originals** | | **about 260 MB** |
| Original video (65 MB in the contract's example) | 65 MB | 11 of them exhaust what is left |

It fits. Hence one rule: over ngrok, originals are downloaded only when the person asks for that one,
after seeing its size. The documentation does not say whether each WebSocket message counts as a
request; if it did, 20,000 would be little, and D8 measures it on the first day.

Mobile data: today the phone never uses it for the computer. Over ngrok there is a second switch,
"Use mobile data", off.

### 7.4 iroh, briefly

[iroh](https://github.com/n0-computer/iroh) (1.7.0, MIT or Apache-2.0 [24]) connects two devices by
their public keys, directly when it can and through relays that only see ciphertext when it cannot.
It would replace ngrok and discovery with one library, without an account. Against it: its public
relays are for "development and testing", limited and without guarantees [38], so depending on it
means running one; and the phone would need a native library instead of OkHttp. The owner chose
ngrok, and since a transport only carries bytes, iroh could be added later as a fourth without
touching the rest.

## 8. What the person sees

**On the computer**, a "Phone" page:

- Before pairing: one button, "Connect a phone". The three switches are there, off and disabled.
- Pairing turns on the transport it was made over, and offers the other of USB and Wi-Fi. ngrok
  always has to be set up.
- Then, for each phone: its name, "Connected by USB" / "by Wi-Fi" / "Away" / "Last seen yesterday",
  and "Remove".
- With no phone, or with the three switches off, the application opens no socket at all.

**On the phone**: the computer's name and the same state in words; the USB question once (5.4); the
notice about mobile data. When a transport changes, only the word changes: nothing to confirm.

When there is no session, the phone does not know why. It says "Waiting for 'Study desk'" and what to
check: the application is open there, this Wi-Fi is the same, or the cable.

## 9. Threat model

| Who | Can | Cannot | What remains |
|---|---|---|---|
| **ngrok, or someone who reads its traffic** | See when, how much, from which addresses; cut the service | Read or change anything; pose as either side | The pattern of use |
| **Someone who finds the ngrok address** | Open connections and use up the monthly quota | Get past the `X-Link` header or the handshake | The remote way stops until next month. USB and Wi-Fi go on |
| **Someone on the same Wi-Fi** | See that something broadcasts; see sizes; interfere | Know whose it is; read; pair | |
| **Someone who photographs the pairing code** | Try to be faster, or to sit in the middle, within 2 minutes, on the same network | Pair without the owner confirming someone else's digits; make both screens agree (5 chances in a million); pose as the computer without the owner confirming that both screens agree | A person who confirms without looking |
| **Somebody else's computer or charger** | Get tethering if the owner turns it on for them | Get an answer from the application | Whatever tethering itself gives |
| **A stolen phone** | Unlocked: everything the application shows, and new requests | Take the key to another device | Until it is removed on the computer |
| **A malicious program on the computer**, same user | Read the key and the token from the store and pose as the computer | – | **Not defended.** That program can read the library directly |
| **A malicious application on the phone** | Connect to our listener | Read our key; complete the handshake | |
| **A lost computer** | Its disk, if not encrypted | – | Forget it on the phone |

Limits the computer applies to a paired phone too, because a stolen phone is still paired: the sizes
and rates of the contract's section 4.7, and its restrictions on links (only `http` and `https`, no
private addresses, only the site's extractors).

The contract watched every socket of yt-dlp from inside. It is another program now, so what a phone
asks for is downloaded through a proxy that PhonoTrainer opens on loopback while it lasts: the proxy
finds each host itself, connects only to public addresses and counts what arrives
(`crates/media/src/gate.rs`). What that does not cover is listed in
`crates/media/src/yt_dlp/confined.rs`.

What is written to logs: the transport, the phone's short id, durations and error codes. Never keys,
codes, addresses, titles or links.

## 10. Where it fits

### 10.1 On the desktop

A new crate, `crates/link` (`pt-link`), for the table in `CLAUDE.md`:

| Crate | Holds | May do I/O |
|---|---|---|
| `link` | identity, pairing, session, the phone's routes, transports | network, its own state files |

```
pt-domain   ports::PhoneLibrary (new trait), and the types it speaks
   ^    ^
   |    +--- pt-app    implements PhoneLibrary over its job service
   +-------- pt-link   uses PhoneLibrary; does not know pt-app
                 ^
src-tauri  joins them, holds the switches, shows the page
```

- `pt-link` is another way into the application, like the window. It gets a `PhoneLibrary` as models
  arrive elsewhere: through a port, chosen by the shell. Its tests use a fake library.
- Transports share one internal trait: *give me streams* (`AsyncRead + AsyncWrite`) *with this rank*.
  Adding one touches one file and the list.
- The ngrok crate sits behind a cargo feature, `remote`. Without it the rest compiles and works.
- `netdev` 0.48.1 (MIT) lists the adapters and gateways. It does not say which adapter is USB, which is
  hardware, nor what Windows thinks of the network, so one module asks Windows, the only one with
  `unsafe`, and another reads `/sys` on Linux.
- The link runs on its own Tokio runtime. Whatever it does, the window never waits for it, and it
  starts only if a phone is paired and a switch is on.

What `PhoneLibrary` offers is in `crates/domain/src/ports/phone_library.rs`, in the words of the domain:
the listing and one job as a phone sees them, its files opened and never named by a path, what a phone may
ask for with the ownership rules of the contract, and one error for each of the contract's codes. The link
adds what is not the library's (section 11), the names of the wire, the limit of deletions per phone and
the line of the log that says who deleted what.

New dependencies, all compatible with GPL-3.0-or-later [24]: `rustls` 0.23.49, `tokio-rustls` 0.26.6,
`hyper` 1.13.1, `hyper-util` 0.1.22, `rcgen` 0.14.12, `aws-lc-rs` 1.20.0, `x509-parser` 0.18.1,
`socket2` 0.6.7, `netdev` 0.48.1, `keyring-core` 1.1.0 and its stores, `qrcode` 0.15.0; and for ngrok
`ngrok` 0.19.1 and `tokio-tungstenite` 0.30.0. HMAC and HKDF come from `aws-lc-rs`.

### 10.2 On Android

To be done by its own packages; nothing was edited. Paths are under `android/`.

| Where | Change |
|---|---|
| `core/network-api` | `ComputerNetworkBinder`, `AllowedPeers`, `AddressPolicy`, `ClockOffset` go. New: `LinkSession` (its transport, its state) and `LinkTransport` |
| `core/network/http/ComputerHttp.kt` | One client per session: socket factory over the stream, pinned trust, HTTP/2, `hello` first |
| `core/network/signing/*`, `guard/CleartextGuard.kt`, `binding/NetworkBinding.kt` | Go |
| `core/network/channel/WebSocketJobChannel.kt` | Becomes a reader of lines |
| `core/network/link/` (new) | The listener, the probe, the ngrok pipe, the one-session rule |
| `core/connectivity/discovery/*` | Same port, other direction, other datagrams |
| `core/connectivity/status/ProbeMachine.kt`, `Prober.kt` | "Is there a session?" instead of probing an address |
| `core/connectivity/pairing/DefaultPairingRepository.kt` | The ceremony of 4.2 |
| `core/datastore/pairing/PairingStore.kt` | Pin, key alias, discovery key, USB answer. The discovery key keeps using `KeystoreCredentialCipher.kt` |
| `core/testing-jvm/computer/*` | The fake computer speaks TLS, HTTP/2 and lines |
| `core/sync/work/SyncWorkers.kt`, `core/requests/android/QueueWorkers.kt` | Open the 20 s listening window first |
| `feature` screens for the computer | Code reader, six digits, USB question, notices |
| `app/src/main/AndroidManifest.xml` | `CAMERA`, `CHANGE_WIFI_MULTICAST_STATE`; later `ACCESS_LOCAL_NETWORK` |
| `app/src/main/res/xml/network_security_config.xml` | No clear text at all |
| `docs/server-contract.md` | Sections 2 to 5 and 7 and 13 replaced by this document; the changes of 3.4 |
| `docs/architecture.md` | 5.1 to 5.5, 6 and 26 |
| `docs/product-spec.md`, `docs/decisions.md` | Pairing, "never mobile data", encryption in version 2 |

Playback does not change: Media3 and Coil read local files only.

## 11. What the earlier phases must have ready

Only what is really needed. "Already so" was read in the branches on 2026-12-24.

| # | Needed | From | State |
|---|---|---|---|
| R1 | `JobId` keeps its form | `domain` | Already so |
| R2 | A finished job appears whole or not at all, and is replaced whole | `app` | Already so in `tauri/pipeline` (`store.rs`) |
| R3 | A **job service in `app` without Tauri types**: create, list, read, cancel, delete, run again, from any thread. The window is one caller among others | `app` | To check |
| R4 | **More than one subscriber to job changes**, each getting `Changed(id)` or `Deleted(id)`. Not only events sent to the window | `app` | To check |
| R5 | The job's record keeps: kind of source, link or original file name, options, dates, status, error **code**, `rerun_of`, and optionally `device_id` and `client_request_id`. It preserves fields it does not know | `app` | To check |
| R6 | `create` with a `client_request_id` already used returns the existing job | `app` | To check |
| R7 | A `library_id` in the workspace, made once. If an old workspace is taken over, its `library.json` stays | `app` | To check |
| R8 | Failures are an enum, without paths, user names or program output in the text | `app`, `media` | Follows the rules of `CLAUDE.md` |
| R9 | A download can be **restricted**: only `http` and `https`, no private addresses, no generic extractor, a maximum length and size | `media` | Ready |
| R10 | One process owns a workspace. A second one is refused, or hands over to the first | `app`, shell | To check. `tauri-plugin-single-instance` 2.5.5 exists |

**Not** needed from them, so that nobody builds it early: checksums of artifacts, `revision`,
renditions, uploads, tombstones of deleted jobs. `pt-link` computes or stores them itself.

## 12. Work plan

Order: session and pairing, USB, Wi-Fi, ngrok. **D** is desktop, **A** is Android, **X** needs the
phone. Every package keeps the checks of `CLAUDE.md` or of `android/AGENTS.md` green.

| Can be tested with… | Packages |
|---|---|
| No phone and no tunnel | D1 to D8 and A1 to A6, up to their last proof |
| The emulator (`adb forward`) | The whole of stage 1 |
| The real phone | X1, X2, and the last proof of stages 2 and 3 |
| The owner's ngrok account | The last proof of D8 and A6 |

### Stage 0. The experiment

| | Does | Files | Done when |
|---|---|---|---|
| **X1** | Section 5.3 | Nothing in the repository; results go into 5.3 | The eleven rows are filled in and the decision is written |

It blocks only stage 2, but it should go first: it is cheap and it can change the main transport.

### Stage 1. Session and pairing

By itself it gives developers a phone or an emulator that pairs and synchronizes through
`adb forward`. It is not yet something for a user.

| | Does | Files | Done when |
|---|---|---|---|
| **D1** | The crate, the computer's identity, the credential store, the list of phones | `Cargo.toml`, `crates/link/{Cargo.toml,src/lib.rs,identity.rs,secrets.rs,devices.rs}`, `CLAUDE.md` (the table) | The identity survives a restart; a removed phone stays 90 days; a fake store in the tests, no secret in any file |
| **D2** | The session over any stream: TLS, HTTP/2, `hello`, limits, one session per phone | `crates/link/src/{session.rs,table.rs}`, `crates/link/tests/session.rs` | Over an in-memory pipe: the refusals of 3.1, TLS 1.2, no `h2`, a fifth handshake, a removed phone; the four rules of 3.5 |
| **D3** | Pairing | `crates/link/src/pairing.rs`, `crates/link/tests/{pairing.rs,vectors.json}` | Fixed vectors for the code, the proofs, the digits; a machine in the middle fails in both modes, and with a known `S` the digits differ; expiry, second use, a sixth start; **reviewed by someone else** |
| **D4** | Reading: `PhoneLibrary`, listing, jobs, artifacts with ranges, events | `crates/domain/src/ports.rs`, `crates/link/src/routes.rs` and `routes/{shape,checksums,files,events}.rs`, `crates/app/src/phone/` | The contract's examples, byte by byte; a download cut at any point and continued is identical; no path in any answer |
| **D5** | Writing: links, uploads in pieces, cancel, delete, run again | `crates/link/src/routes/{orders,uploads,rest}.rs`, `crates/app/src/phone/` | The same id twice makes one job; an upload cut and continued; every limit of 4.7; private links refused |
| **D6** | The page, the switches and the pairing window | `src-tauri/src/{main.rs,commands.rs,events.rs,phone.rs}`, `web/src/features/phone/*` | With no phone paired the process opens no socket (checked by a test); the desktop's tests unchanged |
| **A1** | The session on the phone | `core/network-api/*`, `core/network/{http,link}/*`; removes `signing`, `guard`, `binding` | On the JVM with Conscrypt, the same cases as D2; on the emulator, with a key from the Keystore |
| **A2** | Pairing | `core/connectivity/pairing/*`, `core/datastore/pairing/*`, the computer's screens, `AndroidManifest.xml` | `vectors.json` gives the same results as in D3; both codes; an old pairing is explained and replaced |
| **A3** | Events, state, synchronization | `core/network/channel/*`, `core/connectivity/status/*`, `core/sync/*`, `core/requests/*`, `core/testing-jvm/computer/*` | The existing tests of synchronization and requests pass against the new fake computer |
| **I1** | Both implementations against each other, on loopback | `crates/link/examples/fake_computer.rs`, `android/core/network/src/test/…/InteropTest.kt` | Pairing, listing, a cut download and an upload, between Rust and OkHttp, in one command. Skipped with a message if the binary is not there |

D1 → D2 → D3 and D4 → D5 → D6. A1 needs only this document and D2's cases. A2 needs D3's vectors. I1
joins them.

### Stage 2. USB

It gives the user the main way, without depending on Wi-Fi.

| | Does | Files | Done when |
|---|---|---|---|
| **D7a** | The probe; dialing; watching adapters | `crates/link/src/{probe.rs,supervisor.rs,transport/mod.rs,transport/usb.rs}`, `vectors.json` | With a fake list of adapters: appears, disappears, a network card that is not a phone; probe vectors; **no listening socket** |
| **A4** | Listening on the USB address, answering probes, the question of 5.4, the button to the settings, the notice about mobile data | `core/network/link/*`, `core/connectivity/discovery/*`, settings and computer screens | The same vectors; silence for a stranger's, old or repeated probe; no request after `hello` without the answer; never listening on mobile data |
| **X2** | The real phone and Windows 11, then Linux | `android/docs/` test notes | Pair, synchronize, pull the cable in a 65 MB download, put it back: the file ends identical. Windows never asked for anything |

### Stage 3. Wi-Fi

It gives the automatic connection.

| | Does | Files | Done when |
|---|---|---|---|
| **D7b** | Broadcast per approved network; approving networks | `crates/link/src/transport/lan.rs`, `crates/link/src/networks.rs`, the phone page | Nothing is sent on a network without approval; the timers of 6.1 with a fake clock; on Windows 11 no firewall prompt, as administrator and as an ordinary user |
| **A5** | `MulticastLock`, listening windows for the background tasks | `core/connectivity/platform/*`, `core/sync/work/*`, `core/requests/android/*` | The lock is always released; the window lasts 20 s; on the real phone, a background synchronization with the screen off |

The last proof of the stage: start a download over Wi-Fi, connect the cable, disconnect it. The phone
shows the change, the file arrives identical, and nobody confirms anything.

### Stage 4. ngrok

It gives access from anywhere.

| | Does | Files | Done when |
|---|---|---|---|
| **D8** | The endpoint, the WebSocket as a stream, the token, the domain in `hello`, watching the connection | `crates/link/src/transport/remote.rs` (feature `remote`), the phone page | With a local WebSocket in place of ngrok: the same tests as D2; every other path `404`; a silent connection is restarted. With the account: a day's use, and what ngrok counted |
| **A6** | The WebSocket as a stream, the mobile data switch, sizes before originals | `core/network/link/*`, settings, the clip's screen | Against a local WebSocket: all of I1; slow reading does not fill the memory; nothing over mobile data with the switch off |

### Documents

| | Does | Files | Done when |
|---|---|---|---|
| **A7** | Goes with A1 to A3 | `android/docs/{server-contract,architecture,product-spec,decisions}.md`, notices of third parties | No document describes PT1, plain HTTP or the six-digit code as current |

### Only the owner can decide or do

1. **Accept tethering** as the USB way, with its tap, after X1. Or pay for an EV certificate and a
   Microsoft developer account, and maintain a driver.
2. **X1 and X2**: they need the phone, the cable and somebody looking at both screens.
3. **USB debugging**: X1 needs it off. Turning it on again afterwards is the owner's choice.
4. **ngrok**: create the account, take the token and the domain, and paste them into the
   application. The free plan is enough; no card is needed. Nobody else should see the token.
5. **Pairing the phone again**, since the old pairing is not carried over.
6. **Whether closing the window closes the application.** The link works only while it is running. If
   the phone should synchronize with the window closed, the application needs an icon in the tray.
   Suggested: yes, offered when the first phone is paired.

## 13. What could not be verified

- **Any phone but one**: 5.3 was done with one Samsung on Android 17. Others may use NCM, or behave
  otherwise when the cable goes in locked. What 5.3 still lacks is said in its table.
- Whether Windows 10 has a driver for phones that use NCM. Microsoft's table lists it for Windows 11
  and Windows Server 2022 only [1].
- Whether data flows with Samsung's Auto Blocker on: tethering starts, and no more was seen. Its page
  speaks of "commands" [13]. Android 16's own USB protection [14] was off on that phone.
- Whether newer versions of Android give the accessory function the descriptor that Windows needs.
  The source read is that of Android 13's kernel 5.15.
- What an EV certificate costs.
- How ngrok counts WebSocket messages, and which plans include TLS endpoints: its pages disagree.
- iroh on Android was not studied beyond its documentation.
- Android's key attestation, which could show the computer that the phone's key belongs to our signed
  application, was not studied. The desktop has nothing equivalent.

## 14. Sources

All read on 2026-12-24.

Windows and USB
- [1] Drivers included in Windows (NCM: Windows 11 and Server 2022; RNDIS: Windows 10 and 11):
  <https://learn.microsoft.com/en-us/windows-hardware/drivers/usbcon/supported-usb-classes>
- [2] When WinUSB loads by itself, and signed packages:
  <https://learn.microsoft.com/en-us/windows-hardware/drivers/usbcon/winusb-installation>
- [3] EV certificate for signing drivers:
  <https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/code-signing-reqs>
- [4] Firewall: blocked by default, the prompt, the blocking rules:
  <https://learn.microsoft.com/en-us/windows/security/operating-system-security/network-security/windows-firewall/rules>
- [5] `AllowUnicastResponseToMulticast`, true by default:
  <https://learn.microsoft.com/en-us/powershell/module/netsecurity/set-netfirewallprofile>
- [6] Accessory mode: <https://source.android.com/docs/core/interaction/accessories/aoa> and
  <https://developer.android.com/develop/connectivity/usb/accessory>
- [7] `drivers/usb/gadget/function/f_accessory.c`, branch `android13-5.15`:
  <https://android.googlesource.com/kernel/common/>
- [8] scrcpy, "OTG issues on Windows": <https://github.com/Genymobile/scrcpy/blob/master/FAQ.md> and
  issue 3654
- [9] adb driver on Windows: <https://developer.android.com/studio/run/win-usb>
- [10] `nusb`, Windows and Linux: <https://docs.rs/nusb/latest/nusb/>
- [11] Android Auto's test tool: <https://developer.android.com/training/cars/testing/dhu>
- [12] adb: <https://developer.android.com/tools/adb>
- [13] Samsung Auto Blocker: <https://www.samsung.com/us/support/answer/ANS10003636>
- [14] USB protection in Advanced Protection: <https://support.google.com/android/answer/16778864>
- [15] Turning on USB tethering: <https://support.google.com/android/answer/9059108>

Android
- [16] Local network permission:
  <https://developer.android.com/privacy-and-security/local-network-permission>
- [17] `startTethering` is guarded by `TETHER_PRIVILEGED`, and the only public type is Wi-Fi:
  `Tethering/common/TetheringLib/api/current.txt` of `packages/modules/Connectivity`, branch `main`
- [18] "Default USB configuration": `UsbDefaultFragment.java` and `strings.xml` of
  `packages/apps/Settings`, branch `android16-release`
- [19] `Tethering.java` of `packages/modules/Connectivity`, branch `main`: serving ends when USB
  disconnects
- [20] `MulticastLock`:
  <https://developer.android.com/reference/android/net/wifi/WifiManager.MulticastLock>
- [21] Keystore: <https://developer.android.com/privacy-and-security/keystore>
- [22] `PURPOSE_AGREE_KEY`, API 31:
  <https://developer.android.com/reference/android/security/keystore/KeyProperties>
- [23] `CryptoUpcalls.java`: <https://github.com/google/conscrypt>
- [25] TLS 1.3: <https://developer.android.com/about/versions/10/behavior-changes-all>
- [26] `RealWebSocket.kt`, tag `parent-5.5.0`: <https://github.com/square/okhttp>

Libraries
- [24] Versions, dates and licenses: <https://crates.io>, one page per crate; ZXing on Maven Central

ngrok and iroh
- [30] Plans: <https://ngrok.com/pricing.md>
- [31] Free plan: <https://ngrok.com/docs/pricing-limits/free-plan-limits.md>
- [32] TCP: <https://ngrok.com/docs/gateway/tcp.md>
- [33] TLS: <https://ngrok.com/docs/gateway/tls.md> and
  <https://ngrok.com/docs/pricing-limits/how-ngrok-charges.md>
- [34] What ngrok can see: the page `security-dev-productivity/what-data-ngrok-can-see.md` of its
  documentation
- [35] The crate: <https://github.com/ngrok/ngrok-rust>
- [36] The rewrite: pull request 202 of that repository
- [37] The silent connection: pull request 224
- [38] iroh's relays: <https://docs.iroh.computer/concepts/relays>
- [39] Samsung, "Block USB connections while locked" (read on 2026-12-27):
  <https://www.samsung.com/us/support/troubleshoot/TSG10013048/>
