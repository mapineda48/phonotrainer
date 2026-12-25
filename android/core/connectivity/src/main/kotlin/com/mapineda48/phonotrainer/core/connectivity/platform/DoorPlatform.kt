package com.mapineda48.phonotrainer.core.connectivity.platform

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.door.NetworkPaths
import dagger.hilt.android.qualifiers.ApplicationContext
import java.io.Closeable
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.SocketException
import javax.inject.Inject
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged

/** Lets the broadcasts of the Wi-Fi in: its chip drops what is not addressed to the phone unless somebody asks. */
internal fun interface BroadcastLocks {
  /** From now until what it returns is closed. */
  fun hold(): Closeable
}

/** One `MulticastLock` each time, so that a door that closes late never releases the one of the door after it. */
internal class WifiBroadcastLocks @Inject constructor(
  @param:ApplicationContext private val context: Context,
  private val log: PhonoLog,
) : BroadcastLocks {
  override fun hold(): Closeable {
    val lock = context.getSystemService(WifiManager::class.java)?.createMulticastLock(TAG) ?: return Closeable {}
    lock.setReferenceCounted(false)
    try {
      lock.acquire()
    } catch (e: RuntimeException) {
      // Too many locks, or a maker's restriction. Many phones hear broadcasts without it while the screen is on.
      log.w("connectivity.no_multicast_lock", e)
    }
    return Closeable { if (lock.isHeld) lock.release() }
  }

  companion object {
    /** The name in `dumpsys wifi`. */
    const val TAG: String = "phonotrainer:door"
  }
}

/** Whether the phone's own connection is mobile data, which is what tethering then gives the computer. */
internal interface MobileData {
  /** The first value comes at once. */
  val inUse: Flow<Boolean>
}

internal class DefaultNetworkMobileData @Inject constructor(
  @param:ApplicationContext private val context: Context,
  private val log: PhonoLog,
) : MobileData {
  override val inUse: Flow<Boolean> = callbackFlow {
    // A VPN counts as what carries it: Android gives it the transports of the network below.
    val callback = object : ConnectivityManager.NetworkCallback() {
      override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) {
        trySend(networkCapabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR))
      }

      override fun onLost(network: Network) {
        trySend(false)
      }
    }
    trySend(false)
    val manager = context.getSystemService(ConnectivityManager::class.java)
    val registered = try {
      manager?.registerDefaultNetworkCallback(callback)
      manager != null
    } catch (e: RuntimeException) {
      log.e("connectivity.default_network_unknown", e)
      false
    }
    awaitClose { if (registered) manager?.unregisterNetworkCallback(callback) }
  }.conflate().distinctUntilChanged()
}

internal class AndroidNetworkPaths @Inject constructor() : NetworkPaths {
  override fun bind(handle: Long, socket: DatagramSocket) = Network.fromNetworkHandle(handle).bindSocket(socket)

  override fun isUp(address: Inet4Address): Boolean = try {
    NetworkInterface.getByInetAddress(address)?.isUp == true
  } catch (_: SocketException) {
    false
  }
}
