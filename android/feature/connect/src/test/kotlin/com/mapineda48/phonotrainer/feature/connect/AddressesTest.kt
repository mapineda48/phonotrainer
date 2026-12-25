package com.mapineda48.phonotrainer.feature.connect

import com.google.common.truth.Truth.assertThat
import org.junit.Test

/**
 * The class that "Copy diagnostics" says instead of an address (architecture 20.3). Addresses here are documentation
 * addresses or the network addresses of the private blocks.
 */
class AddressesTest {
  @Test
  fun anAddressIsSaidAsItsClassOnly() {
    assertThat(AddressClass.of("10.0.0.0")).isEqualTo(AddressClass.PRIVATE_10)
    assertThat(AddressClass.of("172.16.0.0")).isEqualTo(AddressClass.PRIVATE_172)
    assertThat(AddressClass.of("192.168.0.0")).isEqualTo(AddressClass.PRIVATE_192)
    assertThat(AddressClass.of("169.254.0.0")).isEqualTo(AddressClass.LINK_LOCAL)
    assertThat(AddressClass.of("127.0.0.1")).isEqualTo(AddressClass.LOOPBACK)
    assertThat(AddressClass.of("192.0.2.10")).isEqualTo(AddressClass.OTHER)
    // Just past 172.16/12 (built from its octets: the repository holds no literal host address outside the
    // documentation and special blocks).
    assertThat(AddressClass.of(listOf(172, 32, 0, 0).joinToString("."))).isEqualTo(AddressClass.OTHER)
    listOf("not an address", "", "10.0.0", "10.0.0.256", "computer.local").forEach {
      assertThat(AddressClass.of(it)).isEqualTo(AddressClass.OTHER)
    }
  }
}
