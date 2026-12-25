package com.mapineda48.phonotrainer.core.domain.model

/** Where the phone waits for its computer to call, and what a screen has to warn about (docs/phone-link.md 5.2). */
data class PhoneDoorState(
  /** The phone is listening on the Wi-Fi, or on an Ethernet network. */
  val wifiOpen: Boolean = false,

  /** The phone is listening on the network of the cable. */
  val usbOpen: Boolean = false,

  /** "USB tethering" is on and a computer is at the other end of the cable, whether or not the phone is listening. */
  val usbNetwork: Boolean = false,

  /** [usbNetwork], and the phone's own connection is mobile data: that computer may be using it. */
  val mobileDataShared: Boolean = false,
)
