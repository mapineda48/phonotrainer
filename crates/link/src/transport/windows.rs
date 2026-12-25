//! What `netdev` does not say on Windows: which adapters are USB, which network devices are plugged
//! without an adapter, which adapters are hardware, and what Windows thinks of each network.
//!
//! This is the only module of the crate with `unsafe`. Windows answers these questions through C
//! functions and one COM object, documented and open to any user, and no crate in use offers them
//! in safe Rust. Nothing survives a call: every pointer is to a local variable or to a buffer
//! whose length goes with it, and what comes back is copied.
#![allow(unsafe_code)]

use std::{collections::HashMap, io, mem::size_of_val, ptr::from_mut};

use netdev::Interface;
use windows::{
    Win32::{
        Devices::DeviceAndDriverInstallation::{
            CM_DEVNODE_STATUS_FLAGS, CM_DRP_COMPATIBLEIDS, CM_DRP_DRIVER,
            CM_GETIDLIST_FILTER_CLASS, CM_GETIDLIST_FILTER_PRESENT,
            CM_Get_DevNode_Registry_PropertyW, CM_Get_DevNode_Status, CM_Get_Device_ID_List_SizeW,
            CM_Get_Device_ID_ListW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CM_PROB,
            CONFIGRET, CR_BUFFER_SMALL, CR_SUCCESS, DN_STARTED,
        },
        NetworkManagement::IpHelper::{GetIfEntry2, MIB_IF_ROW2},
        Networking::NetworkListManager::{
            INetworkConnection, INetworkListManager, NLM_NETWORK_CATEGORY_PRIVATE,
            NetworkListManager,
        },
        System::{
            Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
            },
            Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        },
    },
    core::HSTRING,
};

use super::system::UsbDevice;
use crate::networks::Network;

/// The class of network adapters.
const ADAPTERS: &str = "{4d36e972-e325-11ce-bfc1-08002be10318}";
const TRIES: usize = 5;

/// Those that are plugged and that Windows has started, also when their adapter does not appear.
pub(super) fn usb_devices(_: &[Interface]) -> io::Result<Vec<UsbDevice>> {
    let devices = plugged_adapters()?;
    let devices = devices.iter().filter(|id| is_usb(id));
    Ok(devices.filter_map(|id| usb_device(id)).collect())
}

/// Windows says so of each adapter. Those of virtual machines and VPN are not.
pub(super) fn is_hardware(interface: &Interface) -> bool {
    let mut row = MIB_IF_ROW2 {
        InterfaceIndex: interface.index,
        ..Default::default()
    };
    // SAFETY: the row lives through the call, which finds the adapter by the index in it.
    let result = unsafe { GetIfEntry2(&mut row) };
    /// `HardwareInterface`, the first of the flags.
    const HARDWARE: u8 = 1;
    result.is_ok() && row.InterfaceAndOperStatusFlags._bitfield & HARDWARE != 0
}

/// By adapter. None if the service that knows them does not answer: then the computer looks for
/// phones on no network.
pub(super) fn networks(_: &[Interface]) -> HashMap<String, Network> {
    connected_networks().unwrap_or_else(|error| {
        tracing::debug!(%error, "Windows does not say which networks there are");
        HashMap::new()
    })
}

fn is_usb(device: &str) -> bool {
    let bus = device.get(..4);
    bus.is_some_and(|bus| bus.eq_ignore_ascii_case(r"USB\"))
}

fn usb_device(id: &str) -> Option<UsbDevice> {
    let mut node = 0;
    // SAFETY: the number lives through the call, and the text ends in zero.
    let found =
        unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) };
    let (mut status, mut problem) = (CM_DEVNODE_STATUS_FLAGS(0), CM_PROB(0));
    if found != CR_SUCCESS {
        return None;
    }
    // SAFETY: both numbers live through the call.
    let known = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) };
    if known != CR_SUCCESS || !status.contains(DN_STARTED) {
        return None;
    }
    let driver = property(node, CM_DRP_DRIVER)?.into_iter().next()?;
    let is_standard = property(node, CM_DRP_COMPATIBLEIDS)
        .unwrap_or_default()
        .iter()
        .any(|class| is_standard(class));
    Some(UsbDevice {
        adapter: adapter_of(&driver)?,
        is_standard,
    })
}

/// By the class that the device declares: RNDIS as Android and Microsoft number it, and those of
/// CDC for networks, Ethernet (06) and NCM (0d).
fn is_standard(class: &str) -> bool {
    const NETWORKS: [&str; 4] = [
        "class_e0&subclass_01&prot_03",
        "class_ef&subclass_04&prot_01",
        "class_02&subclass_06",
        "class_02&subclass_0d",
    ];
    let class = class.to_ascii_lowercase();
    NETWORKS.iter().any(|network| class.contains(network))
}

/// The names that Windows gives to the network devices that are plugged now.
fn plugged_adapters() -> io::Result<Vec<String>> {
    let class = HSTRING::from(ADAPTERS);
    let flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
    // Another one can be plugged between the two calls.
    for _ in 0..TRIES {
        let mut length = 0;
        // SAFETY: the number lives through the call, and the text ends in zero.
        check(unsafe { CM_Get_Device_ID_List_SizeW(&mut length, &class, flags) })?;
        let mut names = vec![0; length as usize];
        // SAFETY: the buffer goes with its length, and the text ends in zero.
        match unsafe { CM_Get_Device_ID_ListW(&class, &mut names, flags) } {
            CR_BUFFER_SMALL => {}
            result => {
                check(result)?;
                return Ok(texts(&names));
            }
        }
    }
    Err(io::Error::other("the devices do not stop changing"))
}

fn check(result: CONFIGRET) -> io::Result<()> {
    if result == CR_SUCCESS {
        return Ok(());
    }
    let code = result.0;
    Err(io::Error::other(format!("the device manager says {code}")))
}

/// One or several texts.
fn property(node: u32, name: u32) -> Option<Vec<String>> {
    let mut value = [0_u16; 2048];
    let mut length = u32::try_from(size_of_val(&value)).ok()?;
    // SAFETY: the buffer goes with its length in bytes, and both live through the call.
    let result = unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            node,
            name,
            None,
            Some(from_mut(&mut value).cast()),
            &mut length,
            0,
        )
    };
    (result == CR_SUCCESS).then(|| texts(&value))
}

/// The adapter that belongs to a device, by the entry of its driver.
fn adapter_of(driver: &str) -> Option<String> {
    let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{driver}");
    let mut value = [0_u16; 64];
    let mut length = u32::try_from(size_of_val(&value)).ok()?;
    // SAFETY: the buffer goes with its length in bytes, both live through the call, and the texts
    // end in zero.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(key),
            &HSTRING::from("NetCfgInstanceId"),
            RRF_RT_REG_SZ,
            None,
            Some(from_mut(&mut value).cast()),
            Some(&mut length),
        )
    };
    let adapter = result.is_ok().then(|| texts(&value))?;
    adapter.into_iter().next()
}

/// Windows separates them with a zero, and ends the list with an empty one.
fn texts(list: &[u16]) -> Vec<String> {
    let texts = list.split(|&unit| unit == 0);
    let texts = texts.take_while(|text| !text.is_empty());
    texts.map(String::from_utf16_lossy).collect()
}

/// COM, for this thread and for as long as this lives.
struct Com;

impl Com {
    fn start() -> windows::core::Result<Self> {
        // SAFETY: each success is paired with one `CoUninitialize`, on the same thread because a
        // `Com` does not leave the function that made it.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: see `start`. Every object made since then is gone, being declared later.
        unsafe { CoUninitialize() };
    }
}

fn connected_networks() -> windows::core::Result<HashMap<String, Network>> {
    let _com = Com::start()?;
    // SAFETY: COM is started on this thread.
    let connections = unsafe {
        let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
        manager.GetNetworkConnections()?
    };
    let mut networks = HashMap::new();
    loop {
        let mut next = [None];
        // SAFETY: the slice says its own length. At the end it stays empty.
        unsafe { connections.Next(&mut next, None) }?;
        let [Some(connection)] = next else {
            return Ok(networks);
        };
        // One that ends meanwhile is no reason to lose the others.
        if let Ok((adapter, network)) = network(&connection) {
            networks.insert(adapter, network);
        }
    }
}

fn network(connection: &INetworkConnection) -> windows::core::Result<(String, Network)> {
    // SAFETY: calls on a live object that only return values.
    let (adapter, network, id, category) = unsafe {
        let network = connection.GetNetwork()?;
        let (id, category) = (network.GetNetworkId()?, network.GetCategory()?);
        (connection.GetAdapterId()?, network, id, category)
    };
    // SAFETY: the same.
    let name = unsafe { network.GetName() };
    let network = Network {
        // Windows gives a number to each network, and recognizes it when it comes back.
        mark: id.to_u128().to_be_bytes().to_vec(),
        is_private: category == NLM_NETWORK_CATEGORY_PRIVATE,
        name: name.ok().map(|name| name.to_string()),
    };
    Ok((format!("{{{adapter:?}}}"), network))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_is_a_usb_device_that_declares_a_network() {
        for class in [
            r"USB\Class_E0&SubClass_01&Prot_03",
            r"USB\Class_02&SubClass_0d&Prot_00",
        ] {
            assert!(is_standard(class), "{class}");
        }
        assert!(!is_standard(r"USB\Class_FF&SubClass_FF&Prot_00"));
        assert!(is_usb(r"USB\VID_0000&PID_0000&MI_00\0"));
        assert!(!is_usb(r"PCI\VEN_0000&DEV_0000\0"));
        assert!(!is_usb("US"));
    }

    #[test]
    fn a_list_ends_with_an_empty_text() {
        let list: Vec<u16> = "one\0two\0\0rest".encode_utf16().collect();
        assert_eq!(texts(&list), ["one", "two"]);
        assert!(texts(&[]).is_empty());
    }

    /// Whatever it has: only that Windows can be asked.
    #[test]
    fn this_computer_can_be_asked() {
        let interfaces = netdev::get_interfaces();
        usb_devices(&interfaces).unwrap();
        for interface in &interfaces {
            let is_loopback = interface.is_loopback();
            assert!(!(is_loopback && is_hardware(interface)));
        }
        connected_networks().unwrap();
    }
}
