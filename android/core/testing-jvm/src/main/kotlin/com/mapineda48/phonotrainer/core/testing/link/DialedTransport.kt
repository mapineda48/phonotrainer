package com.mapineda48.phonotrainer.core.testing.link

import com.mapineda48.phonotrainer.core.network.api.LinkStream
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * A way to [computer] over the loopback, where the computer dials and the phone accepts, as over USB and Wi-Fi
 * (docs/phone-link.md 5.2, 6.1). It counts how often a stream was asked of it.
 */
class DialedTransport(private val computer: LinkComputer, override val kind: TransportKind = TransportKind.USB) :
  LinkTransport {
  private val timesAsked = AtomicInteger()

  /** The streams given so far. */
  val streams = CopyOnWriteArrayList<LoopbackStream>()

  val asked: Int get() = timesAsked.get()

  override suspend fun stream(): LinkStream {
    timesAsked.incrementAndGet()
    var accepted: LoopbackStream? = null
    try {
      return withContext(Dispatchers.IO) {
        ServerSocket(0, 1, InetAddress.getLoopbackAddress()).use { phone ->
          computer.dial(phone.localPort, kind)
          LoopbackStream(phone.accept()).also {
            accepted = it
            streams += it
          }
        }
      }
    } catch (e: CancellationException) {
      accepted?.close()
      throw e
    }
  }
}

/** The phone's end of a loopback connection, which can fail in the ways a cable and a network do. */
class LoopbackStream(private val socket: Socket) : LinkStream {
  private val lock = ReentrantLock()
  private val changed = lock.newCondition()
  private var silent = false
  private var stuck = false
  private var closed = false

  val isClosed: Boolean get() = lock.withLock { closed }

  /** From now on nothing arrives, and what the phone sends gets lost: the other end is gone and nobody says so. */
  fun goSilent() = change { silent = true }

  /** Like [goSilent], and a write never ends either: the buffers on the way are full. */
  fun getStuck() = change {
    silent = true
    stuck = true
  }

  override val input: InputStream = object : InputStream() {
    private val real = socket.getInputStream()

    override fun read(): Int {
      val one = ByteArray(1)
      return if (read(one, 0, 1) < 0) -1 else one[0].toInt() and 0xff
    }

    override fun read(b: ByteArray, off: Int, len: Int): Int {
      val count = real.read(b, off, len)
      waitWhile { silent }
      return count
    }
  }

  override val output: OutputStream = object : OutputStream() {
    private val real = socket.getOutputStream()

    override fun write(b: Int) = write(byteArrayOf(b.toByte()), 0, 1)

    override fun write(b: ByteArray, off: Int, len: Int) {
      waitWhile { stuck }
      if (!lock.withLock { silent }) real.write(b, off, len)
    }

    override fun flush() = real.flush()
  }

  override fun close() {
    change { closed = true }
    socket.close()
  }

  private fun change(what: () -> Unit) = lock.withLock {
    what()
    changed.signalAll()
  }

  private fun waitWhile(condition: () -> Boolean) = lock.withLock {
    while (condition() && !closed) changed.await()
    if (closed) throw IOException("The stream is closed.")
  }
}
