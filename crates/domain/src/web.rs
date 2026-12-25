//! Links that come from someone who is not at this computer, and where they may lead.
//!
//! A paired phone may ask for the video of a link. Whoever holds that phone could otherwise have
//! this computer ask its router, or any other device of the network it is in, for a page: things
//! that answer because it is the computer that asks. So every address such a link leads to has to
//! be one that anybody in the world can reach (4.5 of `android/docs/server-contract.md`).
//!
//! The names of a host can change from one question to the next. Whoever connects after asking
//! has to connect to one of the addresses that were checked: [`public_addresses`] gives them.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

use crate::ports::{NameResolver, phone_library::Site};

/// In bytes, once trimmed.
pub const MAX_LINK: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// Not `http` or `https`, without a host, with a user or a password, or too long.
    #[error("that is not a link that can be analyzed")]
    Invalid,
    #[error("the link leads to a private or local address")]
    Refused,
    /// The host has no address, or nobody answered in time.
    #[error("the host of the link was not found")]
    Unresolved,
}

/// A link that is well formed. Where it leads is another question: [`WebLink::check`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebLink {
    text: String,
    host: String,
}

impl WebLink {
    /// Stricter than a browser, which repairs what it is given: what this computer checks and what
    /// the downloader reads later must be the same link.
    pub fn parse(text: &str) -> Result<Self, LinkError> {
        let text = text.trim();
        let is_plain = |c: char| !c.is_whitespace() && !c.is_control() && c != '\\';
        if text.len() > MAX_LINK || !text.chars().all(is_plain) {
            return Err(LinkError::Invalid);
        }
        let authority = authority(text).ok_or(LinkError::Invalid)?;
        let url = Url::parse(text).map_err(|_| LinkError::Invalid)?;
        let host = url.host_str().unwrap_or_default().trim_end_matches('.');
        if authority.is_empty() || authority.contains('@') || host.is_empty() {
            return Err(LinkError::Invalid);
        }
        Ok(Self {
            text: text.to_owned(),
            host: host.to_owned(),
        })
    }

    /// As it was given, without the space around it.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether every address of its host is public now.
    pub fn check(&self, resolver: &dyn NameResolver) -> Result<(), LinkError> {
        public_addresses(&self.host, resolver).map(drop)
    }
}

/// Where a host is, if all its addresses are public. The host is a name or an address, which may
/// have the brackets it has in a link.
pub fn public_addresses(host: &str, resolver: &dyn NameResolver) -> Result<Vec<IpAddr>, LinkError> {
    // It also reads the other ways to write an address, such as a single number.
    let addresses = match Host::parse(host).map_err(|_| LinkError::Unresolved)? {
        Host::Ipv4(address) => vec![address.into()],
        Host::Ipv6(address) => vec![address.into()],
        Host::Domain(name) => {
            let found = resolver.addresses(&name);
            found.map_err(|_| LinkError::Unresolved)?
        }
    };
    if addresses.is_empty() {
        return Err(LinkError::Unresolved);
    }
    match addresses.iter().all(|address| is_public(*address)) {
        true => Ok(addresses),
        false => Err(LinkError::Refused),
    }
}

/// The blocks of IPv4 that lead to this computer, to its network, to many or to nobody (the
/// special-purpose registry of the IANA, and multicast).
const SPECIAL_V4: [([u8; 4], u32); 16] = [
    ([0, 0, 0, 0], 8),
    ([10, 0, 0, 0], 8),
    ([100, 64, 0, 0], 10),
    ([127, 0, 0, 0], 8),
    ([169, 254, 0, 0], 16),
    ([172, 16, 0, 0], 12),
    ([192, 0, 0, 0], 24),
    ([192, 0, 2, 0], 24),
    // The way into 6to4, which is refused below.
    ([192, 88, 99, 0], 24),
    ([192, 168, 0, 0], 16),
    ([198, 18, 0, 0], 15),
    ([198, 51, 100, 0], 24),
    ([203, 0, 113, 0], 24),
    ([224, 0, 0, 0], 4),
    ([240, 0, 0, 0], 4),
    ([255, 255, 255, 255], 32),
];

/// The only block of IPv6 that is given out for the internet. NAT64 (`64:ff9b::/96` and
/// `64:ff9b:1::/48`), the local addresses and multicast are outside it.
const GLOBAL_V6: (u128, u32) = (0x2000 << 112, 3);

/// What is inside that block and still special.
const SPECIAL_V6: [(u128, u32); 4] = [
    // Protocols, and among them Teredo (`2001::/32`), which carries an address of IPv4 inside.
    (0x2001 << 112, 23),
    // Documentation.
    (0x2001_0db8 << 96, 32),
    (0x3fff << 112, 20),
    // 6to4, which carries one too.
    (0x2002 << 112, 16),
];

/// Whether anybody in the world would reach the same place at this address.
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => match address.to_ipv4_mapped() {
            Some(address) => is_public_v4(address),
            None => is_public_v6(address),
        },
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let address = address.to_bits();
    !SPECIAL_V4
        .iter()
        .any(|(block, prefix)| (address ^ u32::from_be_bytes(*block)) >> (32 - prefix) == 0)
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    let address = address.to_bits();
    let is_in = |(block, prefix): &(u128, u32)| (address ^ block) >> (128 - prefix) == 0;
    is_in(&GLOBAL_V6) && !SPECIAL_V6.iter().any(is_in)
}

/// The site of a link, whoever wrote it.
pub fn site(link: &str) -> Site {
    let Ok(url) = Url::parse(link.trim()) else {
        return Site::Other;
    };
    match url.host_str().unwrap_or_default().trim_end_matches('.') {
        "youtube.com" | "www.youtube.com" | "m.youtube.com"
            if url.path().starts_with("/shorts/") =>
        {
            Site::YoutubeShorts
        }
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be" => {
            Site::Youtube
        }
        "x.com" | "twitter.com" | "mobile.twitter.com" | "t.co" => Site::X,
        _ => Site::Other,
    }
}

/// The same link without the user and the password it may have: the window accepts them, and they
/// are of whoever is at the computer.
pub fn without_user(link: &str) -> String {
    match authority(link).and_then(|authority| authority.rsplit_once('@')) {
        Some((user, _)) => link.replacen(&format!("{user}@"), "", 1),
        None => link.to_owned(),
    }
}

/// What is between `http://` and the path.
fn authority(link: &str) -> Option<&str> {
    let (scheme, rest) = link.split_once("://")?;
    let is_web = ["http", "https"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web));
    is_web.then(|| rest.split(['/', '?', '#']).next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, collections::HashMap, io, sync::Mutex};

    use super::*;

    /// Answers what it was given, and counts the questions.
    #[derive(Default)]
    struct Names(HashMap<&'static str, Vec<&'static str>>, Mutex<Cell<u32>>);

    impl NameResolver for Names {
        fn addresses(&self, host: &str) -> io::Result<Vec<IpAddr>> {
            let asked = self.1.lock().unwrap();
            asked.set(asked.get() + 1);
            let addresses = self.0.get(host).ok_or(io::ErrorKind::NotFound)?;
            Ok(addresses.iter().map(|a| a.parse().unwrap()).collect())
        }
    }

    // hygiene: test-vector begin
    #[test]
    fn only_what_anybody_can_reach_is_public() {
        for address in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "100.127.255.255",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.8",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.19.255.255",
            "198.51.100.7",
            "203.0.113.7",
            "224.0.0.251",
            "239.255.255.250",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::7f00:1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.1.1",
            // NAT64, also of an address that would be public on its own.
            "64:ff9b::c0a8:101",
            "64:ff9b::808:808",
            "64:ff9b:1::1",
            "100::1",
            // Teredo and 6to4.
            "2001::1",
            "2001:0:808:808::1",
            "2002:c0a8:101::1",
            "2002:808:808::1",
            "2001:db8::1",
            "3fff::1",
            "5f00::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "fec0::1",
            "ff02::fb",
        ] {
            assert!(!is_public(address.parse().unwrap()), "{address}");
        }
        for address in [
            "1.1.1.1",
            "8.8.8.8",
            "11.0.0.1",
            "100.63.255.255",
            "100.128.0.1",
            "172.15.0.1",
            "172.32.0.1",
            "192.0.1.1",
            "192.167.0.1",
            "198.17.0.1",
            "223.255.255.255",
            "::ffff:8.8.8.8",
            "2001:200::1",
            "2001:4860:4860::8888",
            "2606:4700:4700::1111",
            "2a00:1450::1",
        ] {
            assert!(is_public(address.parse().unwrap()), "{address}");
        }
    }

    #[test]
    fn a_link_is_read_like_the_downloader_will() {
        let long = format!("https://example.org/{}", "a".repeat(MAX_LINK));
        for link in [
            "",
            "youtu.be/abc",
            "ftp://example.org/a",
            "file:///etc/passwd",
            "https://",
            "https:///watch",
            "https:/example.org/",
            "https:example.org",
            "https://?v=1",
            "https://exa mple.org/",
            "https://example.org/a\tb",
            "https://example.org\\@192.168.1.1/",
            "https://user@example.org/",
            "https://user:password@example.org/",
            "https://@example.org/",
            "https://example.org:port/",
            "https://[::1/",
            &long,
        ] {
            assert_eq!(WebLink::parse(link), Err(LinkError::Invalid), "{link}");
        }
        for (link, host) in [
            ("  HTTPS://youtu.be/abc\n", "youtu.be"),
            ("http://EXAMPLE.org.:8080?a=b@c", "example.org"),
            ("https://ejemplo.example/@user/1", "ejemplo.example"),
            ("https://ñandú.example/", "xn--and-6ma2c.example"),
            // However an address is written, it is that address.
            ("http://2130706433/", "127.0.0.1"),
            ("http://0x7f.1/", "127.0.0.1"),
            ("http://[::1]:80/", "[::1]"),
        ] {
            let link = WebLink::parse(link).unwrap();
            assert_eq!(link.host, host);
            assert_eq!(link.as_str(), link.as_str().trim());
        }
    }

    #[test]
    fn every_address_of_the_host_counts() {
        let names = Names(
            HashMap::from([
                ("good.example", vec!["8.8.8.8", "2606:4700::1"]),
                ("mixed.example", vec!["8.8.8.8", "192.168.1.1"]),
                ("router.example", vec!["192.168.1.1"]),
                ("empty.example", vec![]),
            ]),
            Mutex::default(),
        );
        let check = |link: &str| WebLink::parse(link).unwrap().check(&names);
        assert_eq!(check("https://good.example/a"), Ok(()));
        assert_eq!(check("https://mixed.example/a"), Err(LinkError::Refused));
        assert_eq!(check("https://router.example/a"), Err(LinkError::Refused));
        assert_eq!(check("https://empty.example/a"), Err(LinkError::Unresolved));
        assert_eq!(check("https://nobody.example"), Err(LinkError::Unresolved));
        let asked = names.1.lock().unwrap().get();
        assert_eq!(asked, 5);

        for link in [
            "http://127.1/",
            "http://[::ffff:10.0.0.1]/",
            "http://010.0.0.1/",
        ] {
            // An address that begins with a zero is in base eight: this one is 8.0.0.1.
            let expected = match link.contains("010") {
                true => Ok(()),
                false => Err(LinkError::Refused),
            };
            assert_eq!(check(link), expected, "{link}");
        }
        // There was nothing to ask.
        assert_eq!(names.1.lock().unwrap().get(), asked);
    }

    #[test]
    fn a_link_is_shown_without_its_user() {
        for (link, shown) in [
            ("https://me:secret@example.org/a", "https://example.org/a"),
            ("https://me@example.org", "https://example.org"),
            ("https://example.org/@me/1", "https://example.org/@me/1"),
            ("https://example.org?to=a@b", "https://example.org?to=a@b"),
            ("not a link", "not a link"),
        ] {
            assert_eq!(without_user(link), shown);
        }
    }
    // hygiene: test-vector end

    #[test]
    fn the_site_is_known_by_its_host() {
        for (link, expected) in [
            ("https://youtu.be/abc", Site::Youtube),
            ("https://www.youtube.com/watch?v=abc", Site::Youtube),
            ("https://music.youtube.com/shorts/abc", Site::Youtube),
            ("https://M.YouTube.com/shorts/abc", Site::YoutubeShorts),
            ("https://t.co/abc", Site::X),
            ("https://x.com/someone/status/1", Site::X),
            ("https://notx.com/", Site::Other),
            ("https://youtube.com.example.org/shorts/abc", Site::Other),
            ("", Site::Other),
        ] {
            assert_eq!(site(link), expected, "{link}");
        }
    }
}
