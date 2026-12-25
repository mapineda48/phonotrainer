package com.mapineda48.phonotrainer.core.network.link

import com.mapineda48.phonotrainer.core.network.api.LinkStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketAddress
import java.time.Duration
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Deferred
import okio.AsyncTimeout

/** The address every session claims to be at: OkHttp wants one, and nothing ever connects to it. */
internal val NOWHERE: InetAddress =
  InetAddress.getByAddress(LinkParameters.SERVER_NAME, byteArrayOf(127, 0, 0, 1))

/**
 * A transport's [stream] in the shape TLS and OkHttp want: a socket that is already connected. No system socket is
 * ever made for it, so everything that would touch one (options, addresses) is answered here.
 *
 * It is also where the end of a session shows: whoever gives up on the connection (the other side, a PING without an
 * answer, this app) closes this socket, and [ended] completes.
 *
 * A write that waits longer than [stuckAfter] ends the stream. HTTP/2 needs it: OkHttp sends its PINGs through the
 * same writer, so while an upload is stuck in a cable that was pulled, no PING leaves and none can go unanswered.
 */
internal class StreamSocket(private val stream: LinkStream, stuckAfter: Duration) : Socket() {
  private val closed = AtomicBoolean()
  private val end = CompletableDeferred<Unit>()
  private val watched = WatchedOutput(stuckAfter)

  /** Completes when this socket, and the transport's stream with it, has been closed, by whichever side. */
  val ended: Deferred<Unit> get() = end

  override fun getInputStream(): InputStream = stream.input

  override fun getOutputStream(): OutputStream = watched

  override fun close() {
    if (!closed.compareAndSet(false, true)) return
    try {
      stream.close()
    } finally {
      end.complete(Unit)
    }
  }

  override fun isClosed(): Boolean = closed.get()

  override fun isConnected(): Boolean = true

  override fun isBound(): Boolean = true

  override fun isInputShutdown(): Boolean = false

  override fun isOutputShutdown(): Boolean = false

  override fun connect(endpoint: SocketAddress?) = Unit

  override fun connect(endpoint: SocketAddress?, timeout: Int) = Unit

  override fun bind(bindpoint: SocketAddress?) = Unit

  // A stream has no half: TLS says goodbye in its own way before it closes the whole.
  override fun shutdownInput() = Unit

  override fun shutdownOutput() = Unit

  override fun getInetAddress(): InetAddress = NOWHERE

  override fun getPort(): Int = LinkParameters.PORT

  override fun getLocalAddress(): InetAddress = NOWHERE

  override fun getLocalPort(): Int = 0

  override fun getRemoteSocketAddress(): SocketAddress = InetSocketAddress(NOWHERE, LinkParameters.PORT)

  override fun getLocalSocketAddress(): SocketAddress = InetSocketAddress(NOWHERE, 0)

  // The limits on reading are the session's: one for the handshake, one per request, and the PINGs.
  override fun setSoTimeout(timeout: Int) = Unit

  override fun getSoTimeout(): Int = 0

  override fun setTcpNoDelay(on: Boolean) = Unit

  override fun getTcpNoDelay(): Boolean = true

  override fun setKeepAlive(on: Boolean) = Unit

  override fun getKeepAlive(): Boolean = false

  override fun setSoLinger(on: Boolean, linger: Int) = Unit

  override fun getSoLinger(): Int = -1

  override fun toString(): String = "StreamSocket(${if (isClosed) "closed" else "open"})"

  private inner class WatchedOutput(stuckAfter: Duration) : OutputStream() {
    private val limit = object : AsyncTimeout() {
      override fun timedOut() = this@StreamSocket.close()
    }.apply { timeout(stuckAfter.toNanos(), TimeUnit.NANOSECONDS) }

    override fun write(b: Int) = write(byteArrayOf(b.toByte()), 0, 1)

    @Synchronized
    override fun write(b: ByteArray, off: Int, len: Int) = whileOpen { stream.output.write(b, off, len) }

    @Synchronized
    override fun flush() = whileOpen { stream.output.flush() }

    /** Once closed, nothing touches the network: TLS says goodbye when it closes, on whatever thread that happens. */
    private fun whileOpen(block: () -> Unit) {
      if (isClosed) throw IOException("The stream is closed.")
      limit.withTimeout(block)
    }

    override fun close() = this@StreamSocket.close()
  }
}

/** The stream of a TCP connection, which is what USB and Wi-Fi give. Closing a socket wakes who waits on it. */
internal class TcpStream(private val socket: Socket) : LinkStream {
  override val input: InputStream = socket.getInputStream()
  override val output: OutputStream = socket.getOutputStream()

  override fun close() = socket.close()
}
