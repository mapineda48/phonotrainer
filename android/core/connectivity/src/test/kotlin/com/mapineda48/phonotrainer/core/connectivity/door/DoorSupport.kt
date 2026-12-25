package com.mapineda48.phonotrainer.core.connectivity.door

import com.mapineda48.phonotrainer.core.connectivity.platform.BroadcastLocks
import com.mapineda48.phonotrainer.core.connectivity.platform.UsbTethering
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.network.api.LinkStream
import com.mapineda48.phonotrainer.core.network.api.ProbeKey
import com.mapineda48.phonotrainer.core.testing.link.ComputerProbe
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.BindException
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.time.Instant
import kotlin.time.Duration
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.withTimeoutOrNull

internal fun address(literal: String): Inet4Address = InetAddress.getByName(literal) as Inet4Address

internal fun keyOf(name: String): ProbeKey = ProbeKey(ServerId("srv_$name"), ByteArray(32) { name.hashCode().toByte() })

/** A probe that the computer with [key] sent [at] that time. */
internal fun probe(key: ProbeKey, at: Instant): ByteArray = ComputerProbe.of(key.bytes, at)

internal class FakeTethering(first: UsbNetwork? = null) : UsbTethering {
  override val network = MutableStateFlow(first)
}

internal class CountedLocks : BroadcastLocks {
  var held = 0
    private set
  var taken = 0
    private set

  override fun hold(): Closeable {
    held++
    taken++
    var open = true
    return Closeable {
      check(open) { "A lock was released twice." }
      open = false
      held--
    }
  }
}

/** The sockets of the phone in virtual time: what arrives is put in them, and what leaves is kept. */
internal class FakeSockets : DoorSockets {
  /** The sockets that are open. As on the system, a port is of one socket only. */
  val hearing = LinkedHashMap<DoorNetwork, FakeProbeSocket>()
  val waiting = LinkedHashMap<Int, FakeCallSocket>()

  /** How many times a socket for probes was asked for, and what the next ones find. */
  var openings = 0
  var trouble: IOException? = null
  private var nextPort = 40_000

  override suspend fun hear(network: DoorNetwork): ProbeSocket {
    openings++
    trouble?.let { throw it }
    if (network in hearing) throw BindException("Address already in use")
    return FakeProbeSocket { hearing -= network }.also { hearing[network] = it }
  }

  override suspend fun listen(network: DoorNetwork): CallSocket {
    val port = nextPort++
    return FakeCallSocket(network, port) { waiting -= port }.also { waiting[port] = it }
  }
}

internal class FakeProbeSocket(private val closing: () -> Unit) : ProbeSocket {
  private val inbox = Channel<Heard>(Channel.UNLIMITED)
  val answers = ArrayList<Pair<ByteArray, InetSocketAddress>>()
  var read = 0

  /** What happens at the very moment of an answer. */
  var onAnswer: () -> Unit = {}

  fun arrive(bytes: ByteArray, from: InetSocketAddress) {
    inbox.trySend(Heard(bytes, from))
  }

  /** The system kills the socket and says so to whoever waits on it. */
  fun die() {
    inbox.close(IOException("Software caused connection abort"))
  }

  override suspend fun receive(within: Duration): Heard? =
    withTimeoutOrNull(within) { inbox.receive() }.also { if (it != null) read++ }

  override suspend fun answer(bytes: ByteArray, to: InetSocketAddress) {
    answers += bytes to to
    onAnswer()
  }

  override fun close() = closing()
}

internal class FakeCallSocket(val network: DoorNetwork, override val port: Int, private val closing: () -> Unit) :
  CallSocket {
  private val inbox = Channel<Connection>(Channel.UNLIMITED)

  /** Dead without a word: it takes no connection and does not fail. */
  var deaf = false

  /** Dead, and it says so when it is asked again. */
  var dead = false

  fun arrive(connection: Connection) {
    if (!deaf && !dead) inbox.trySend(connection)
  }

  override suspend fun accept(within: Duration): Connection? {
    if (dead) throw IOException("Invalid argument")
    return withTimeoutOrNull(within) { inbox.receive() }
  }

  override fun close() = closing()
}

internal class FakeConnection(override val from: InetAddress) : Connection {
  var closed = false
    private set

  override fun stream(): LinkStream = object : LinkStream {
    override val input: InputStream = ByteArrayInputStream(byteArrayOf())
    override val output: OutputStream = ByteArrayOutputStream()

    override fun close() = this@FakeConnection.close()
  }

  override fun close() {
    closed = true
  }
}
