//! What `netdev` does not say on Linux: which adapters are USB, and which are hardware. The kernel
//! shows it in `/sys/class/net/<adapter>/device`, which any user can read.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use netdev::Interface;

use super::system::UsbDevice;
use crate::networks::Network;

const ADAPTERS: &str = "/sys/class/net";

/// Those that are plugged. A device whose adapter is missing is not looked for: that failure is of
/// Windows.
pub(super) fn usb_devices(interfaces: &[Interface]) -> io::Result<Vec<UsbDevice>> {
    let devices = interfaces.iter().filter_map(|interface| {
        let device = device(Path::new(ADAPTERS), &interface.name)?;
        is_usb(&device).then(|| UsbDevice {
            adapter: interface.name.clone(),
            is_standard: is_standard(&device),
        })
    });
    Ok(devices.collect())
}

/// Bridges, tunnels and the adapters of containers have no device.
pub(super) fn is_hardware(interface: &Interface) -> bool {
    device(Path::new(ADAPTERS), &interface.name).is_some()
}

/// The router tells one network from another. No program is asked whether the network is private,
/// so the person is.
pub(super) fn networks(interfaces: &[Interface]) -> HashMap<String, Network> {
    let networks = interfaces.iter().filter_map(|interface| {
        let router = interface.gateway.as_ref()?.mac_addr;
        // Nobody has spoken to it yet.
        if router == netdev::MacAddr::zero() {
            return None;
        }
        let network = Network {
            mark: router.octets().to_vec(),
            is_private: false,
            name: None,
        };
        Some((interface.name.clone(), network))
    });
    networks.collect()
}

fn device(adapters: &Path, name: &str) -> Option<PathBuf> {
    let device = adapters.join(name).join("device").canonicalize().ok()?;
    (!device.starts_with("/sys/devices/virtual")).then_some(device)
}

/// It, or what it is part of, hangs from the USB bus.
fn is_usb(device: &Path) -> bool {
    device.ancestors().any(|part| {
        let bus = fs::read_link(part.join("subsystem"));
        bus.is_ok_and(|bus| bus.ends_with("bus/usb"))
    })
}

/// By the class that the device declares: RNDIS as Android and Microsoft number it, and those of
/// CDC for networks, Ethernet (06) and NCM (0d).
fn is_standard(device: &Path) -> bool {
    let read = |name| fs::read_to_string(device.join(name)).unwrap_or_default();
    let class = [
        read("bInterfaceClass"),
        read("bInterfaceSubClass"),
        read("bInterfaceProtocol"),
    ];
    matches!(
        [class[0].trim(), class[1].trim(), class[2].trim()],
        ["e0", "01", "03"] | ["ef", "04", "01"] | ["02", "06" | "0d", _]
    )
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    /// A computer with an adapter `usb0` whose device declares a class, on a bus.
    fn computer(bus: &str, class: [&str; 3]) -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let hub = root.path().join("devices/pci0/usb1/1-2");
        let device = hub.join("1-2:1.0");
        fs::create_dir_all(&device).unwrap();
        fs::create_dir_all(root.path().join("bus").join(bus)).unwrap();
        fs::create_dir_all(root.path().join("net/usb0")).unwrap();
        symlink(format!("../../../../bus/{bus}"), hub.join("subsystem")).unwrap();
        let names = [
            "bInterfaceClass",
            "bInterfaceSubClass",
            "bInterfaceProtocol",
        ];
        for (name, value) in names.iter().zip(class) {
            fs::write(device.join(name), format!("{value}\n")).unwrap();
        }
        symlink(&device, root.path().join("net/usb0/device")).unwrap();
        root
    }

    #[test]
    fn a_phone_is_a_usb_device_that_declares_a_network() {
        for (bus, class, usb, standard) in [
            ("usb", ["e0", "01", "03"], true, true),
            ("usb", ["02", "0d", "00"], true, true),
            ("usb", ["ff", "ff", "00"], true, false),
            ("pci", ["02", "0d", "00"], false, true),
        ] {
            let root = computer(bus, class);
            let device = device(&root.path().join("net"), "usb0").unwrap();
            assert_eq!(is_usb(&device), usb, "{bus} {class:?}");
            assert_eq!(is_standard(&device), standard, "{bus} {class:?}");
        }
    }

    #[test]
    fn what_has_no_device_is_not_hardware() {
        let root = computer("usb", ["e0", "01", "03"]);
        fs::create_dir_all(root.path().join("net/docker0")).unwrap();
        assert_eq!(device(&root.path().join("net"), "docker0"), None);
    }

    #[test]
    fn the_adapters_of_this_computer_can_be_read() {
        let interfaces = netdev::get_interfaces();
        assert!(interfaces.iter().any(|interface| interface.name == "lo"));
        for interface in &interfaces {
            assert!(interface.name != "lo" || !is_hardware(interface));
        }
        usb_devices(&interfaces).unwrap();
    }
}
