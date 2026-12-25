package com.mapineda48.phonotrainer.core.connectivity.platform

import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import androidx.test.core.app.ApplicationProvider
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.door.UsbNetwork
import java.net.Inet4Address
import java.net.InetAddress
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowNetwork
import org.robolectric.shadows.ShadowNetworkCapabilities

/** What the platform says about USB tethering and mobile data, as the door and the screens read it. */
@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class DoorPlatformTest {
  private val context: Context = ApplicationProvider.getApplicationContext()
  private val cable = UsbNetwork(InetAddress.getByName("198.51.100.1") as Inet4Address, 24)

  private fun shared(vararg names: String): Intent = Intent(AndroidUsbTethering.ACTION_TETHER_STATE_CHANGED)
    .putStringArrayListExtra(AndroidUsbTethering.EXTRA_SHARED, arrayListOf(*names))

  @Test
  @Suppress("DEPRECATION") // sendStickyBroadcast: it is how the system sends this one
  fun beforeAndroid16TheBroadcastTellsWhichInterfaceIsShared() = runTest {
    context.sendStickyBroadcast(shared("wlan1"))
    val tethering = AndroidUsbTethering(context, StandardTestDispatcher(testScheduler), PhonoLog.NONE) { name ->
      cable.takeIf { name == "usb0" }
    }
    val seen = ArrayList<UsbNetwork?>()
    val watching = launch { tethering.network.collect { seen += it } }
    fun deliver() {
      shadowOf(context.mainLooper).idle()
      runCurrent()
    }
    runCurrent()
    deliver()
    // The phone's own hotspot is shared too.
    assertThat(seen).containsExactly(null)

    context.sendStickyBroadcast(shared("wlan1", "usb0"))
    deliver()
    assertThat(seen).containsExactly(null, cable).inOrder()

    context.sendStickyBroadcast(shared())
    deliver()
    assertThat(seen).containsExactly(null, cable, null).inOrder()

    watching.cancel()
    runCurrent()
    val receivers = shadowOf(context as android.app.Application).registeredReceivers
    assertThat(receivers.any { it.intentFilter.hasAction(AndroidUsbTethering.ACTION_TETHER_STATE_CHANGED) }).isFalse()
  }

  @Test
  fun onlyTheNamesOfUsbAreOfUsb() {
    val shared = listOf("usb0", "rndis0", "ncm0", "wlan0", "swlan0", "ap0", "eth0", "bt-pan", "usb", "myusb0")

    assertThat(AndroidUsbTethering.usbNames(shared)).containsExactly("usb0", "rndis0", "ncm0")
  }

  @Test
  fun theAddressIsReadAgainWhileTheInterfaceIsThere() = runTest {
    val shared = MutableStateFlow(emptySet<String>())
    var address: UsbNetwork? = null
    val seen = ArrayList<UsbNetwork?>()
    val watching = launch { usbNetwork(shared) { address }.collect { seen += it } }
    runCurrent()

    shared.value = setOf("usb0")
    advanceTimeBy(2.seconds)
    assertThat(seen).containsExactly(null)

    address = cable
    advanceTimeBy(600.milliseconds)
    assertThat(seen).containsExactly(null, cable).inOrder()

    val moved = cable.copy(address = InetAddress.getByName("203.0.113.1") as Inet4Address)
    address = moved
    advanceTimeBy(5.seconds)
    shared.value = emptySet()
    runCurrent()
    assertThat(seen).containsExactly(null, cable, moved, null).inOrder()
    watching.cancel()
  }

  @Test
  fun mobileDataIsInUseWhenItIsTheDefaultNetwork() = runTest {
    val manager = context.getSystemService(ConnectivityManager::class.java)
    val before = shadowOf(manager).networkCallbacks.toSet()
    val seen = ArrayList<Boolean>()
    val watching = launch { DefaultNetworkMobileData(context, PhonoLog.NONE).inUse.collect { seen += it } }
    runCurrent()
    val callback = (shadowOf(manager).networkCallbacks - before).single()
    val network = ShadowNetwork.newInstance(1)
    fun over(vararg transports: Int) = ShadowNetworkCapabilities.newInstance().also { capabilities ->
      transports.forEach { shadowOf(capabilities).addTransportType(it) }
      callback.onCapabilitiesChanged(network, capabilities)
      runCurrent()
    }

    over(NetworkCapabilities.TRANSPORT_WIFI)
    over(NetworkCapabilities.TRANSPORT_CELLULAR)
    over(NetworkCapabilities.TRANSPORT_WIFI, NetworkCapabilities.TRANSPORT_VPN)
    over(NetworkCapabilities.TRANSPORT_CELLULAR, NetworkCapabilities.TRANSPORT_VPN)
    callback.onLost(network)
    runCurrent()

    assertThat(seen).containsExactly(false, true, false, true, false).inOrder()
    watching.cancel()
    runCurrent()
    assertThat(shadowOf(manager).networkCallbacks - before).isEmpty()
  }

  @Test
  fun theLockOfTheWifiIsHeldUntilItIsClosed() {
    val held = WifiBroadcastLocks(context, PhonoLog.NONE).hold()
    val wifi = shadowOf(context.getSystemService(android.net.wifi.WifiManager::class.java))
    assertThat(wifi.activeLockCount).isEqualTo(1)

    held.close()
    held.close()
    assertThat(wifi.activeLockCount).isEqualTo(0)
  }
}
