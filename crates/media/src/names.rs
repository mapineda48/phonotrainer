//! Asking the system where a host is.

use std::{
    io,
    net::{IpAddr, ToSocketAddrs},
    sync::mpsc,
    thread,
    time::Duration,
};

use pt_domain::ports::NameResolver;

/// The system may take half a minute to give up, and somebody is waiting.
const PATIENCE: Duration = Duration::from_secs(3);

/// The names as this computer sees them, its `hosts` file included.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemNames;

impl NameResolver for SystemNames {
    fn addresses(&self, host: &str) -> io::Result<Vec<IpAddr>> {
        let host = host.to_owned();
        let (tell, told) = mpsc::sync_channel(1);
        // Nothing can stop the question, so the thread is left to it.
        thread::Builder::new()
            .name("names".to_owned())
            .spawn(move || {
                let found = (host.as_str(), 0).to_socket_addrs();
                let found = found.map(|all| all.map(|address| address.ip()).collect());
                // Nobody listens if it took too long.
                let _ = tell.send(found);
            })?;
        told.recv_timeout(PATIENCE)
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_knows_its_own_name() {
        let addresses = SystemNames.addresses("localhost").unwrap();
        assert!(!addresses.is_empty());
        assert!(addresses.iter().all(IpAddr::is_loopback));
    }
}
