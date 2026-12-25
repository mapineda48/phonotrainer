package com.mapineda48.phonotrainer.core.connectivity.door

import com.mapineda48.phonotrainer.core.domain.model.NetworkKind
import com.mapineda48.phonotrainer.core.domain.model.NetworkSnapshot
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import java.net.Inet4Address
import java.net.InetAddress
import java.nio.ByteBuffer

/** A network where the computer may be, as the phone listens on it (docs/phone-link.md 5.2, 6.4). */
internal sealed interface DoorNetwork {
  val kind: TransportKind

  /** The phone's address there. */
  val address: Inet4Address
  val prefixLength: Int

  /**
   * Where the computer sends its probes on this network. The phone hears them on this address and no other, so that
   * the system itself drops whatever comes by mobile data or a VPN.
   */
  val probed: Inet4Address

  /** Whether [other] belongs to this network. */
  fun holds(other: InetAddress): Boolean =
    other is Inet4Address && (bits(other) xor bits(address)) and mask(prefixLength) == 0
}

/** The network of USB tethering. The computer asks its gateway, which is the phone. */
internal data class UsbNetwork(override val address: Inet4Address, override val prefixLength: Int) : DoorNetwork {
  override val kind: TransportKind get() = TransportKind.USB
  override val probed: Inet4Address get() = address
}

/** A Wi-Fi or Ethernet network, which Android knows by [handle]. The computer asks everybody on it. */
internal data class WifiNetwork(
  val handle: Long,
  override val address: Inet4Address,
  override val prefixLength: Int,
) : DoorNetwork {
  override val kind: TransportKind get() = TransportKind.WIFI
  override val probed: Inet4Address = ipv4(bits(address) or mask(prefixLength).inv())

  companion object {
    /** The longest prefix that leaves a network an address for everybody. */
    private const val LONGEST_PREFIX = 30

    /** The Wi-Fi or Ethernet network of [snapshot], which is there whatever the phone's default network is. */
    fun of(snapshot: NetworkSnapshot): WifiNetwork? {
      if (snapshot.kind != NetworkKind.WIFI && snapshot.kind != NetworkKind.ETHERNET) return null
      val handle = snapshot.networkHandle ?: return null
      val address = snapshot.ipv4?.let(::ipv4) ?: return null
      val prefixLength = snapshot.prefixLength?.takeIf { it in 1..LONGEST_PREFIX } ?: return null
      return WifiNetwork(handle, address, prefixLength)
    }
  }
}

private const val OCTETS = 4

private fun bits(address: Inet4Address): Int = ByteBuffer.wrap(address.address).int

private fun mask(prefixLength: Int): Int = if (prefixLength == 0) 0 else -1 shl (Int.SIZE_BITS - prefixLength)

private fun ipv4(bits: Int): Inet4Address =
  InetAddress.getByAddress(ByteBuffer.allocate(Int.SIZE_BYTES).putInt(bits).array()) as Inet4Address

/** [literal], made from its octets so that nothing is ever resolved. */
private fun ipv4(literal: String): Inet4Address? {
  val octets = literal.split('.').map { it.toIntOrNull()?.takeIf { octet -> octet in 0..0xff } ?: return null }
  if (octets.size != OCTETS) return null
  return InetAddress.getByAddress(ByteArray(OCTETS) { octets[it].toByte() }) as Inet4Address
}
