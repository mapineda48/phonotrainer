package com.mapineda48.phonotrainer.core.connectivity.door

import com.mapineda48.phonotrainer.core.connectivity.discovery.DiscoveryProtocol
import com.mapineda48.phonotrainer.core.connectivity.discovery.LinkDatagrams
import com.mapineda48.phonotrainer.core.network.api.LinkStream
import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketAddress
import java.net.SocketTimeoutException
import kotlin.coroutines.resumeWithException
import kotlin.time.Duration
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

/** The sockets of the door. Every function fails with an [IOException] when the network or the socket is gone. */
internal interface DoorSockets {
  /** Hears the probes that arrive on [network], and answers from the same port, which is what a firewall lets in. */
  suspend fun hear(network: DoorNetwork): ProbeSocket

  /** Waits for connections on a free port of the phone's address on [network]. */
  suspend fun listen(network: DoorNetwork): CallSocket
}

/** A datagram and who sent it. One that is longer than a probe is cut, but never to the length of a probe. */
internal class Heard(val bytes: ByteArray, val from: InetSocketAddress)

internal interface ProbeSocket : Closeable {
  /** The next datagram, or null if none came [within] that time. */
  suspend fun receive(within: Duration): Heard?

  suspend fun answer(bytes: ByteArray, to: InetSocketAddress)
}

internal interface CallSocket : Closeable {
  val port: Int

  /** The next connection, or null if none came [within] that time. */
  suspend fun accept(within: Duration): Connection?
}

/** A connection that somebody opened to the phone. */
internal interface Connection : Closeable {
  val from: InetAddress

  fun stream(): LinkStream
}

/** What only the platform can do about the way a datagram leaves. */
internal interface NetworkPaths {
  /** Ties [socket] to the network Android knows by [handle], whatever the default network is. */
  @Throws(IOException::class)
  fun bind(handle: Long, socket: DatagramSocket)

  /** Whether [address] is the phone's on an interface that is up. */
  fun isUp(address: Inet4Address): Boolean
}

/**
 * [DoorSockets] of the system. How an answer leaves is decided here, and it is the opposite on each network:
 *
 * - **Wi-Fi**: the socket is bound to the network. When the Wi-Fi is weak Android makes mobile data the default
 *   network, and an ordinary socket answers through it even with the address of the Wi-Fi as its own.
 * - **USB**: the socket is not bound to any network, because the routes of tethering serve only those. An ordinary
 *   socket falls back to the default network once the cable is out, so it is asked before each answer.
 *
 * On a Wi-Fi the probes come to the broadcast address, and a socket bound to it hears them, and nothing that comes by
 * another network. But Android sends nothing from such a socket ("Network is unreachable"), so another one, with the
 * phone's address and the same port, answers.
 *
 * The socket that waits for connections needs neither: an accepted one keeps to the network it came by. On two networks
 * with the same addresses nothing in Java tells which one that was, and the phone's address decides.
 */
internal class SystemDoorSockets(
  private val paths: NetworkPaths,
  private val io: CoroutineDispatcher,
  private val port: Int = DiscoveryProtocol.PORT,
) : DoorSockets {
  // Never SO_REUSEADDR: with it another application could take the port while it is open here.
  override suspend fun hear(network: DoorNetwork): ProbeSocket = opening {
    val hearing = bound(network, network.probed)
    hearing.closedOnFailure {
      val answering = if (network.probed == network.address) hearing else bound(network, network.address)
      SystemProbeSocket(network, hearing, answering)
    }
  }

  private fun bound(network: DoorNetwork, address: Inet4Address): DatagramSocket {
    val socket = DatagramSocket(null as SocketAddress?)
    return socket.closedOnFailure {
      if (network is WifiNetwork) paths.bind(network.handle, socket)
      socket.broadcast = false
      socket.bind(InetSocketAddress(address, port))
      socket
    }
  }

  override suspend fun listen(network: DoorNetwork): CallSocket =
    opening { SystemCallSocket(ServerSocket(0, BACKLOG, network.address)) }

  /**
   * What was opened always reaches the caller, who closes it. In two steps, because coming back from another dispatcher
   * to who was cancelled meanwhile loses the result, even with [NonCancellable] there.
   */
  private suspend fun <T> opening(open: () -> T): T = withContext(NonCancellable) { withContext(io) { open() } }

  /** Runs [call], which waits on [socket]. Cancelled, it closes the socket: nothing else wakes who waits on one. */
  private suspend fun <T> waitingOn(socket: Closeable, discard: (T) -> Unit = {}, call: () -> T): T =
    suspendCancellableCoroutine { waiter ->
      waiter.invokeOnCancellation { closeQuietly(socket) }
      io.dispatch(waiter.context) {
        runCatching(call).fold(
          { result -> waiter.resume(result) { _, unwanted, _ -> discard(unwanted) } },
          waiter::resumeWithException,
        )
      }
    }

  private inner class SystemProbeSocket(
    private val network: DoorNetwork,
    private val hearing: DatagramSocket,
    private val answering: DatagramSocket,
  ) : ProbeSocket {
    override suspend fun receive(within: Duration): Heard? = waitingOn(hearing) {
      val packet = DatagramPacket(ByteArray(LinkDatagrams.PROBE_BYTES + 1), LinkDatagrams.PROBE_BYTES + 1)
      nullOnTimeout(within, hearing::setSoTimeout) {
        hearing.receive(packet)
        Heard(packet.data.copyOf(packet.length), InetSocketAddress(packet.address, packet.port))
      }
    }

    override suspend fun answer(bytes: ByteArray, to: InetSocketAddress) = waitingOn(answering) {
      if (network is UsbNetwork && !paths.isUp(network.address)) throw IOException("The USB network is gone.")
      answering.send(DatagramPacket(bytes, bytes.size, to))
    }

    override fun close() {
      hearing.close()
      answering.close()
    }
  }

  private inner class SystemCallSocket(private val socket: ServerSocket) : CallSocket {
    override val port: Int = socket.localPort

    override suspend fun accept(within: Duration): Connection? = waitingOn(socket, { closeQuietly(it) }) {
      nullOnTimeout(within, socket::setSoTimeout) { SystemConnection(socket.accept()) }
    }

    override fun close() = closeQuietly(socket)
  }

  private class SystemConnection(private val socket: Socket) : Connection {
    override val from: InetAddress = socket.inetAddress

    // HTTP/2 over TLS sends small records that wait for an answer.
    override fun stream(): LinkStream = TcpStream(socket.apply { tcpNoDelay = true })

    override fun close() = closeQuietly(socket)
  }

  private companion object {
    /** Connections that wait to be accepted. The computer opens one; the rest are strangers. */
    const val BACKLOG = 4

    fun <T> nullOnTimeout(within: Duration, limit: (Int) -> Unit, wait: () -> T): T? = try {
      limit(within.inWholeMilliseconds.coerceIn(1, Int.MAX_VALUE.toLong()).toInt())
      wait()
    } catch (_: SocketTimeoutException) {
      null
    }

    inline fun <T> DatagramSocket.closedOnFailure(prepare: () -> T): T = try {
      prepare()
    } catch (e: IOException) {
      close()
      throw e
    }

    fun closeQuietly(socket: Closeable?) {
      try {
        socket?.close()
      } catch (_: IOException) {
        // Nothing is left to do with it.
      }
    }
  }
}

/** The stream of a TCP connection, which is what USB and Wi-Fi give. Closing a socket wakes who waits on it. */
private class TcpStream(private val socket: Socket) : LinkStream {
  override val input: InputStream = socket.getInputStream()
  override val output: OutputStream = socket.getOutputStream()

  override fun close() = socket.close()
}
