package com.mapineda48.phonotrainer.core.connectivity.door

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.os.ParcelFileDescriptor
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.discovery.DiscoveryProtocol
import com.mapineda48.phonotrainer.core.connectivity.platform.AndroidNetworkMonitor
import com.mapineda48.phonotrainer.core.connectivity.platform.AndroidNetworkPaths
import com.mapineda48.phonotrainer.core.connectivity.platform.AndroidUsbTethering
import com.mapineda48.phonotrainer.core.connectivity.platform.WifiBroadcastLocks
import com.mapineda48.phonotrainer.core.domain.api.Clock
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.network.api.IncomingCall
import com.mapineda48.phonotrainer.core.network.api.ProbeKey
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.testing.link.ComputerProbe
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketTimeoutException
import java.time.Instant
import java.time.ZoneId
import java.time.ZoneOffset
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * What only Android can say about the phone's door (docs/phone-link.md 6): how it routes, what it does to sockets, and
 * its lock. The emulator has a Wi-Fi and a mobile network, both with the same addresses, so only the binding of a
 * socket tells them apart. The computer is in this process and broadcasts on the Wi-Fi, which gives the phone a copy.
 */
@RunWith(AndroidJUnit4::class)
internal class PhoneDoorDeviceTest {
  private val context: Context = InstrumentationRegistry.getInstrumentation().targetContext
  private val manager = context.getSystemService(ConnectivityManager::class.java)
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
  private val key = ProbeKey(ServerId("srv_desk"), ByteArray(32) { it.toByte() })
  private val sockets = SystemDoorSockets(AndroidNetworkPaths(), Dispatchers.IO)
  private val clock = object : Clock {
    override fun now(): Instant = Instant.now()

    override fun zone(): ZoneId = ZoneOffset.UTC
  }
  private val doorway = PhoneDoorway(
    AndroidNetworkMonitor(context, PhonoLog.NONE), AndroidUsbTethering(context, Dispatchers.IO, PhonoLog.NONE), sockets,
    WifiBroadcastLocks(context, PhonoLog.NONE), clock, scope, Dispatchers.Default, TimeSource.Monotonic, PhonoLog.NONE,
  )
  private lateinit var wifi: Network

  @Before
  fun waitForTheWifi() = runBlocking<Unit> {
    shell("svc wifi enable")
    eventually("a mobile network") { networkWith(NetworkCapabilities.TRANSPORT_CELLULAR) }
    wifi = eventually("a Wi-Fi network") { networkWith(NetworkCapabilities.TRANSPORT_WIFI) }
  }

  @After
  fun close() = scope.cancel()

  /**
   * Seen on a phone: with a weak Wi-Fi, mobile data was the default network, and the answer to a probe that had come
   * over the Wi-Fi left through it. The counters of the interfaces say which way each datagram goes.
   */
  @Test
  fun anAnswerLeavesByTheWifiWhileMobileDataIsTheDefaultNetwork() = runBlocking<Unit> {
    withMobileDataAsDefault { mobile ->
      val wifiName = checkNotNull(linkOf(wifi).interfaceName)
      val mobileName = checkNotNull(linkOf(mobile).interfaceName)
      val gateway = InetSocketAddress(gatewayOf(wifi), DISCARD)
      val datagram = ByteArray(39)

      sockets.hear(wifiDoor()).use { door ->
        val before = sentBy(wifiName) to sentBy(mobileName)
        repeat(MANY) { door.answer(datagram, gateway) }
        delay(1.seconds)
        assertThat(sentBy(wifiName) - before.first).isAtLeast(MANY)
        assertThat(sentBy(mobileName) - before.second).isLessThan(MANY / 2)
      }

      // The bug itself: an ordinary socket, even with the phone's address on the Wi-Fi.
      DatagramSocket(InetSocketAddress(wifiDoor().address, 0)).use { ordinary ->
        val before = sentBy(mobileName)
        repeat(MANY) { ordinary.send(DatagramPacket(datagram, datagram.size, gateway)) }
        delay(1.seconds)
        assertThat(sentBy(mobileName) - before).isAtLeast(MANY)
      }
    }
  }

  @Test
  fun aComputerGetsInByTheWifiWhileMobileDataIsTheDefaultNetwork() = runBlocking<Unit> {
    withMobileDataAsDefault {
      listening { calls ->
        Computer().use { computer ->
          computer.call(computer.ask()).use { socket ->
            val call = withTimeout(5.seconds) { calls.receive() }
            assertThat(call.transport.kind).isEqualTo(TransportKind.WIFI)
            assertThat(call.computer).isEqualTo(key.computer)
            call.transport.stream().use { stream ->
              socket.getOutputStream().write(7)
              assertThat(stream.input.read()).isEqualTo(7)
            }
          }
        }
      }
    }
  }

  @Test
  fun theLockAndThePortsLastAsLongAsTheListening() = runBlocking<Unit> {
    assertThat(heldLocks()).doesNotContain(WifiBroadcastLocks.TAG)
    var port = 0

    listening {
      assertThat(heldLocks()).contains(WifiBroadcastLocks.TAG)
      Computer().use { port = it.ask() }
    }

    assertThat(heldLocks()).doesNotContain(WifiBroadcastLocks.TAG)
    sockets.hear(wifiDoor()).close()
    assertThat(runCatching { Socket(wifiDoor().address, port).close() }.exceptionOrNull())
      .isInstanceOf(IOException::class.java)
  }

  @Test
  fun theDoorFollowsTheWifi() = runBlocking<Unit> {
    listening {
      shell("svc wifi disable")
      withTimeout(30.seconds) { doorway.open.first { it.isEmpty() } }
      assertThat(heldLocks()).doesNotContain(WifiBroadcastLocks.TAG)

      shell("svc wifi enable")
      withTimeout(60.seconds) { doorway.open.first { it.isNotEmpty() } }
      wifi = eventually("the Wi-Fi again") { networkWith(NetworkCapabilities.TRANSPORT_WIFI) }
      Computer().use { assertThat(it.ask()).isGreaterThan(0) }
    }
  }

  private suspend fun listening(block: suspend CoroutineScope.(Channel<IncomingCall>) -> Unit) =
    withContext(Dispatchers.IO) {
      coroutineScope {
        val calls = Channel<IncomingCall>(Channel.UNLIMITED)
        val listening = launch { doorway.listen(listOf(key)).collect(calls::send) }
        try {
          withTimeout(20.seconds) { doorway.open.first { it.isNotEmpty() } }
          assertThat(doorway.open.value.map { it.kind }).containsExactly(TransportKind.WIFI)
          block(calls)
        } finally {
          listening.cancelAndJoin()
        }
      }
    }

  /** The paired computer, on the Wi-Fi of the phone. */
  private inner class Computer : AutoCloseable {
    private val address = wifiDoor().address
    private val socket = DatagramSocket(null).apply {
      wifi.bindSocket(this)
      broadcast = true
      bind(InetSocketAddress(address, 0))
      soTimeout = 2_000
    }

    /** Asks everybody on the Wi-Fi whether the phone is there; the port where it is. */
    fun ask(): Int {
      val answer = DatagramPacket(ByteArray(100), 100)
      repeat(TRIES) {
        val probe = ComputerProbe.of(key.bytes, Instant.now())
        socket.send(DatagramPacket(probe, probe.size, wifiDoor().probed, DiscoveryProtocol.PORT))
        try {
          socket.receive(answer)
          // The firewall of a computer lets in only what comes from the port it asked.
          assertThat(answer.port).isEqualTo(DiscoveryProtocol.PORT)
          return ComputerProbe.portIn(answer.data)
        } catch (_: SocketTimeoutException) {
          // A datagram may be lost.
        }
      }
      throw AssertionError("The phone does not answer.")
    }

    fun call(port: Int): Socket = Socket().apply {
      try {
        bind(InetSocketAddress(address, 0))
        connect(InetSocketAddress(address, port), 2_000)
      } catch (e: IOException) {
        close()
        throw e
      }
    }

    override fun close() = socket.close()
  }

  /**
   * Runs [block] with a Wi-Fi that does not reach the internet, as Android sees it, so that the mobile network becomes
   * the default one while the Wi-Fi stays connected.
   */
  private suspend fun withMobileDataAsDefault(block: suspend (mobile: Network) -> Unit) {
    eventually("mobile data that reaches the internet") {
      networkWith(NetworkCapabilities.TRANSPORT_CELLULAR)?.takeIf(::reachesInternet)
    }
    try {
      CHECKS.forEach { shell("settings put global $it http://127.0.0.1:9/") }
      connectAgain()
      val mobile = checkNotNull(manager.activeNetwork)
      assertWithMessage("mobile data is the default")
        .that(isOver(mobile, NetworkCapabilities.TRANSPORT_CELLULAR)).isTrue()
      block(mobile)
      assertWithMessage("mobile data is still the default").that(manager.activeNetwork).isEqualTo(mobile)
    } finally {
      CHECKS.forEach { shell("settings delete global $it") }
      connectAgain()
      eventually("the Wi-Fi as the default network") { manager.activeNetwork.takeIf { it == wifi } }
    }
  }

  /** Android looks for the internet when a Wi-Fi connects; a network that has reached it already is not asked again. */
  private suspend fun connectAgain() {
    shell("svc wifi disable")
    eventually("the end of the Wi-Fi") { Unit.takeIf { networkWith(NetworkCapabilities.TRANSPORT_WIFI) == null } }
    shell("svc wifi enable")
    wifi = eventually("the Wi-Fi again") { networkWith(NetworkCapabilities.TRANSPORT_WIFI) }
    delay(3.seconds)
  }

  private fun wifiDoor(): WifiNetwork {
    val address = linkOf(wifi).linkAddresses.first { it.address is Inet4Address }
    return WifiNetwork(wifi.networkHandle, address.address as Inet4Address, address.prefixLength)
  }

  @Suppress("DEPRECATION") // allNetworks: a callback for each question would say the same later
  private fun networkWith(transport: Int): Network? =
    manager.allNetworks.firstOrNull { isOver(it, transport) && manager.getLinkProperties(it).hasIpv4() }

  private fun LinkProperties?.hasIpv4() = this?.linkAddresses.orEmpty().any { it.address is Inet4Address }

  private fun isOver(network: Network, transport: Int) =
    manager.getNetworkCapabilities(network)?.hasTransport(transport) == true

  private fun reachesInternet(network: Network) =
    manager.getNetworkCapabilities(network)?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true

  private fun linkOf(network: Network): LinkProperties = checkNotNull(manager.getLinkProperties(network))

  private fun gatewayOf(network: Network): InetAddress =
    linkOf(network).routes.firstNotNullOf { route ->
      route.gateway?.takeIf { it is Inet4Address && !it.isAnyLocalAddress }
    }

  /** How many packets have left by the interface called [name]: the tenth number of its line. */
  private fun sentBy(name: String): Int = shell("cat /proc/net/dev").lines()
    .first { it.trim().startsWith("$name:") }.substringAfter(':').trim().split(Regex(" +"))[9].toInt()

  /** The part of the system's report about the locks held now: a log of the old ones comes after it. */
  private fun heldLocks(): String = shell("dumpsys wifi").substringAfter("Multicast Locks held:", "").take(500)

  private suspend fun <T : Any> eventually(what: String, within: Duration = 60.seconds, look: () -> T?): T {
    val began = TimeSource.Monotonic.markNow()
    while (began.elapsedNow() < within) {
      look()?.let { return it }
      delay(500.milliseconds)
    }
    throw AssertionError("Without $what after $within.")
  }

  private fun shell(command: String): String {
    val output = InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command)
    return ParcelFileDescriptor.AutoCloseInputStream(output).bufferedReader().use { it.readText() }
  }

  private companion object {
    const val DISCARD = 9
    const val MANY = 200
    const val TRIES = 3

    /** Where Android looks to know whether a network reaches the internet. */
    val CHECKS = listOf("captive_portal_https_url", "captive_portal_http_url", "captive_portal_fallback_url")
  }
}
