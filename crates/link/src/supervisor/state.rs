//! What the window shows about how the phones are reached.

use serde::Serialize;

use crate::{
    devices::DeviceId,
    networks::{Approval, NetworkId},
    session::Transport,
    settings::Switches,
};

/// Everything at once, so that no two parts of it disagree.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LinkState {
    pub switches: Switches,
    pub usb: UsbState,
    pub wifi: WifiState,
    /// The computer goes out to the internet through a phone, which may be on mobile data. It
    /// cannot be changed from here: the person has to know.
    pub internet_through_phone: bool,
    /// Where the computer is, while Wi-Fi is on or a phone is being paired. If the person has not
    /// answered about one of them, this is the moment to ask.
    pub networks: Vec<NetworkState>,
    /// Those that are paired.
    pub phones: Vec<PhoneState>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbState {
    #[default]
    Off,
    /// No phone is paired.
    Idle,
    /// No phone shares its network over USB: the cable, or "USB tethering", is missing.
    Unplugged,
    /// The phone shares its network and the computer has not made its adapter. The person has to
    /// turn "USB tethering" off and on.
    TurnOffAndOn,
    /// Something is there. If it is a phone with the application open, it answers in a moment.
    Looking,
    Connected,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WifiState {
    #[default]
    Off,
    /// No phone is paired, or all are connected in a better way.
    Idle,
    /// The computer is on no network where a phone could be.
    NoNetwork,
    /// The person has approved none of the networks: see [`LinkState::networks`].
    NotApproved,
    Looking,
    Connected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NetworkState {
    pub id: NetworkId,
    /// What the system calls it, if it does. It is not kept.
    pub name: Option<String>,
    pub approval: Approval,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PhoneState {
    pub device_id: DeviceId,
    pub name: String,
    /// Over what it is connected now.
    pub transport: Option<Transport>,
    /// The credential store lost the secret with which it is called. It cannot be found until it
    /// is paired again.
    pub needs_pairing: bool,
}
