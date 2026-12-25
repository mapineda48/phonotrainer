package com.mapineda48.phonotrainer.core.connectivity.door

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.discovery.LinkDatagrams
import com.mapineda48.phonotrainer.core.connectivity.platform.NetworkTracker
import com.mapineda48.phonotrainer.core.connectivity.platform.Transport
import com.mapineda48.phonotrainer.core.network.api.IncomingCall
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.testing.TestClock
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeNetworkMonitor
import com.mapineda48.phonotrainer.core.testing.link.ComputerProbe
import java.io.IOException
import java.net.BindException
import java.net.ConnectException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketTimeoutException
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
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
import org.junit.Assert.assertThrows
import org.junit.Test

/**
 * The door with the sockets of the system, on the loopback, where every address of `127.0.0.0/8` is the phone's. A
 * network of four addresses has there a broadcast address that is one more, 127.0.0.3.
 */
class SystemDoorSocketsTest {
  private val ways = Ways()
  private val computer = DatagramSocket(InetSocketAddress("127.0.0.2", 0)).apply { soTimeout = 5_000 }
  private val key = keyOf("desk")
  private val clock = TestClock()
  private val port = DatagramSocket(0).use { it.localPort }
  private val sockets = SystemDoorSockets(ways, Dispatchers.IO, port)
  private val monitor = FakeNetworkMonitor(FakeNetworkMonitor.offline())
  private val tethering = FakeTethering()
  private val locks = CountedLocks()

  @After
  fun close() = computer.close()

  /** What binds a socket to a network, and which one each socket leaves by. */
  private class Ways : NetworkPaths {
    private val bound = ConcurrentHashMap<DatagramSocket, Long>()

    @Volatile var up = true

    /** Holds a socket that is being opened. */
    @Volatile var opening: () -> Unit = {}

    override fun bind(handle: Long, socket: DatagramSocket) {
      check(!socket.isBound) { "Android binds to a network first." }
      opening()
      bound[socket] = handle
    }

    override fun isUp(address: Inet4Address): Boolean = up

    /** The network that a datagram sent from [address] and [port] leaves by; null is the default one. */
    fun of(address: InetAddress, port: Int): Long? =
      bound.entries.singleOrNull { it.key.localPort == port && it.key.localAddress == address }?.value
  }

  private fun CoroutineScope.doorway() = PhoneDoorway(
    monitor, tethering, sockets, locks, clock, this, Dispatchers.Default, TimeSource.Monotonic, PhonoLog.NONE,
  )

  private fun ask(to: InetAddress) = probe(key, clock.now()).let {
    computer.send(DatagramPacket(it, it.size, InetSocketAddress(to, port)))
  }

  private fun answer(): DatagramPacket =
    DatagramPacket(ByteArray(100), 100).also(computer::receive)

  private fun DatagramPacket.portToCall(): Int {
    assertThat(length).isEqualTo(LinkDatagrams.HERE_BYTES)
    return ComputerProbe.portIn(data)
  }

  /** With a [doorway] that listens with real threads until [block] ends. */
  private fun listening(block: suspend CoroutineScope.(PhoneDoorway, Channel<IncomingCall>) -> Unit) = runBlocking {
    withContext(Dispatchers.IO) {
      coroutineScope {
        val doorway = doorway()
        val calls = Channel<IncomingCall>(Channel.UNLIMITED)
        val listening = launch { doorway.listen(listOf(key)).collect(calls::send) }
        withTimeout(20.seconds) { block(doorway, calls) }
        listening.cancelAndJoin()
      }
    }
    assertThat(locks.held).isEqualTo(0)
  }

  /**
   * Seen on a phone: with a weak Wi-Fi, mobile data was the default network, and the answer of an ordinary socket to a
   * probe that came over the Wi-Fi left through it and was lost.
   */
  @Test
  fun overWifiTheAnswerLeavesByTheWifiAlsoWhenMobileDataIsTheDefaultNetwork() = listening { doorway, _ ->
    val tracker = NetworkTracker()
    tracker.homeCapabilities(handle = 100, transport = Transport.WIFI, validated = false)
    tracker.homeAddress(100, "127.0.0.1", 30)
    monitor.state.value = tracker.cellular(200, available = true)
    doorway.open.first { it.isNotEmpty() }

    ask(address("127.0.0.3"))
    val answer = answer()

    assertThat(answer.port).isEqualTo(port)
    // From the phone's address and not from the one it hears on, which Android sends nothing from.
    assertThat(answer.address).isEqualTo(address("127.0.0.1"))
    assertThat(ways.of(answer.address, answer.port)).isEqualTo(100)
    assertThat(locks.held).isEqualTo(1)
  }

  /** The routes of tethering serve only the sockets that are bound to no network. */
  @Test
  fun overUsbTheAnswerLeavesByASocketThatIsBoundToNone() = listening { doorway, calls ->
    tethering.network.value = UsbNetwork(address("127.0.0.1"), 24)
    doorway.open.first { it.isNotEmpty() }

    ask(address("127.0.0.1"))
    val answer = answer()

    assertThat(answer.port).isEqualTo(port)
    assertThat(ways.of(answer.address, answer.port)).isNull()
    assertThat(locks.taken).isEqualTo(0)

    Socket().use { socket ->
      socket.bind(InetSocketAddress(computer.localAddress, 0))
      socket.connect(InetSocketAddress(address("127.0.0.1"), answer.portToCall()))
      val call = calls.receive()
      assertThat(call.transport.kind).isEqualTo(TransportKind.USB)
      assertThat(call.computer).isEqualTo(key.computer)
      call.transport.stream().use { stream ->
        socket.getOutputStream().write(byteArrayOf(1, 2))
        assertThat(ByteArray(2).also { stream.input.read(it) }).isEqualTo(byteArrayOf(1, 2))
        stream.output.write(3)
        assertThat(socket.getInputStream().read()).isEqualTo(3)
      }
      assertThat(socket.getInputStream().read()).isEqualTo(-1)
    }
  }

  /** An ordinary socket would send it by the default network, which may be mobile data. */
  @Test
  fun withTheCableOutNoAnswerLeaves() = listening { doorway, _ ->
    tethering.network.value = UsbNetwork(address("127.0.0.1"), 24)
    doorway.open.first { it.isNotEmpty() }
    computer.soTimeout = 500

    ways.up = false
    ask(address("127.0.0.1"))
    assertThrows(SocketTimeoutException::class.java) { answer() }

    ways.up = true
    ask(address("127.0.0.1"))
    assertThat(answer().port).isEqualTo(port)
  }

  @Test
  fun aPortStillInUseIsTakenWhenItIsFree() {
    val other = DatagramSocket(InetSocketAddress("127.0.0.1", port))
    listening { doorway, _ ->
      tethering.network.value = UsbNetwork(address("127.0.0.1"), 24)
      delay(1_500)
      assertThat(doorway.open.value).isEmpty()

      other.close()
      doorway.open.first { it.isNotEmpty() }
      ask(address("127.0.0.1"))
      assertThat(answer().port).isEqualTo(port)
    }
  }

  @Test
  fun whenTheListeningEndsNothingIsLeftOpen() {
    var toCall = 0
    listening { doorway, _ ->
      tethering.network.value = UsbNetwork(address("127.0.0.1"), 24)
      doorway.open.first { it.isNotEmpty() }
      ask(address("127.0.0.1"))
      toCall = answer().portToCall()
    }

    DatagramSocket(InetSocketAddress("127.0.0.1", port)).close()
    assertThrows(ConnectException::class.java) { Socket("127.0.0.1", toCall).close() }
  }

  @Test
  fun whoWaitsOnASocketIsWokenWhenNobodyWantsItAnyMore() = runBlocking<Unit> {
    val network = UsbNetwork(address("127.0.0.1"), 24)
    val probes = sockets.hear(network)
    val calls = sockets.listen(network)
    val hearing = async(Dispatchers.Default) { probes.receive(1.minutes) }
    val waiting = async(Dispatchers.Default) { calls.accept(1.minutes) }
    delay(300)

    withTimeout(5.seconds) {
      hearing.cancelAndJoin()
      waiting.cancelAndJoin()
    }

    assertThrows(IOException::class.java) { runBlocking { probes.receive(1.seconds) } }
    assertThrows(IOException::class.java) { runBlocking { calls.accept(1.seconds) } }
  }

  @Test
  fun aSocketThatOpensWhenNobodyWantsItAnyMoreIsClosed() = runBlocking<Unit> {
    val network = WifiNetwork(100, address("127.0.0.1"), 30)
    val reached = CountDownLatch(1)
    val goOn = CountDownLatch(1)
    ways.opening = {
      reached.countDown()
      goOn.await(5, TimeUnit.SECONDS)
    }
    val door = launch(Dispatchers.Default) { sockets.hear(network).use { awaitCancellation() } }
    assertThat(withContext(Dispatchers.IO) { reached.await(5, TimeUnit.SECONDS) }).isTrue()

    door.cancel()
    goOn.countDown()
    door.join()

    ways.opening = {}
    sockets.hear(network).close()
  }

  @Test
  fun aPortIsNeverShared() = runBlocking<Unit> {
    val network = UsbNetwork(address("127.0.0.1"), 24)
    sockets.hear(network).use {
      assertThrows(BindException::class.java) { runBlocking { sockets.hear(network).close() } }
    }
  }

  @Test
  fun aDatagramLongerThanAProbeDoesNotPassForOne() = runBlocking<Unit> {
    sockets.hear(UsbNetwork(address("127.0.0.1"), 24)).use { socket ->
      val long = probe(key, clock.now()) + ByteArray(1_000)
      computer.send(DatagramPacket(long, long.size, InetSocketAddress("127.0.0.1", port)))

      assertThat(checkNotNull(socket.receive(5.seconds)).bytes).hasLength(LinkDatagrams.PROBE_BYTES + 1)
    }
  }
}
