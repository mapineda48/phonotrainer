package com.mapineda48.phonotrainer.core.connectivity.door

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.NetworkKind
import com.mapineda48.phonotrainer.core.domain.model.NetworkSnapshot
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import java.net.InetAddress
import org.junit.Test

/** Which networks have a door, and where the computer's probes arrive on them (docs/phone-link.md 5.2, 6.1). */
class DoorNetworkTest {
  private fun snapshot(kind: NetworkKind, ipv4: String? = "192.0.2.20", prefixLength: Int? = 24) =
    NetworkSnapshot(kind, 100, ipv4, prefixLength, vpnActive = false, validated = false)

  @Test
  fun theComputerAsksEverybodyOnAWifiAndThePhoneAloneOnACable() {
    assertThat(checkNotNull(WifiNetwork.of(snapshot(NetworkKind.WIFI))).probed).isEqualTo(address("192.0.2.255"))
    assertThat(checkNotNull(WifiNetwork.of(snapshot(NetworkKind.WIFI, "192.0.2.20", 28))).probed)
      .isEqualTo(address("192.0.2.31"))
    assertThat(UsbNetwork(address("192.0.2.129"), 24).probed).isEqualTo(address("192.0.2.129"))
  }

  @Test
  fun onlyWifiAndEthernetNetworksWithAnAddressHaveADoor() {
    assertThat(WifiNetwork.of(snapshot(NetworkKind.ETHERNET))?.kind).isEqualTo(TransportKind.WIFI)
    listOf(
      snapshot(NetworkKind.MOBILE_ONLY),
      snapshot(NetworkKind.NONE),
      snapshot(NetworkKind.WIFI, ipv4 = null),
      snapshot(NetworkKind.WIFI, prefixLength = null),
      snapshot(NetworkKind.WIFI, prefixLength = 0),
      snapshot(NetworkKind.WIFI, prefixLength = 31),
      snapshot(NetworkKind.WIFI, ipv4 = "computer.invalid"),
      snapshot(NetworkKind.WIFI, ipv4 = "192.0.2.256"),
      snapshot(NetworkKind.WIFI, ipv4 = "192.0.2"),
    ).forEach { assertThat(WifiNetwork.of(it)).isNull() }
  }

  @Test
  fun aNetworkHoldsItsOwnAddressesOnly() {
    val network = UsbNetwork(address("192.0.2.129"), 25)

    assertThat(network.holds(address("192.0.2.200"))).isTrue()
    assertThat(network.holds(address("192.0.2.100"))).isFalse()
    assertThat(network.holds(address("198.51.100.200"))).isFalse()
    assertThat(network.holds(InetAddress.getByName("2001:db8::1"))).isFalse()
  }
}
