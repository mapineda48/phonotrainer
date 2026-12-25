package com.mapineda48.phonotrainer.core.connectivity.door

import com.mapineda48.phonotrainer.core.common.di.ApplicationScope
import com.mapineda48.phonotrainer.core.common.di.DefaultDispatcher
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.discovery.LinkDatagrams
import com.mapineda48.phonotrainer.core.connectivity.discovery.LinkProbe
import com.mapineda48.phonotrainer.core.connectivity.discovery.SeenProbes
import com.mapineda48.phonotrainer.core.connectivity.platform.BroadcastLocks
import com.mapineda48.phonotrainer.core.connectivity.platform.UsbTethering
import com.mapineda48.phonotrainer.core.domain.api.Clock
import com.mapineda48.phonotrainer.core.domain.spi.NetworkMonitor
import com.mapineda48.phonotrainer.core.network.api.IncomingCall
import com.mapineda48.phonotrainer.core.network.api.IncomingCalls
import com.mapineda48.phonotrainer.core.network.api.LinkStream
import com.mapineda48.phonotrainer.core.network.api.LinkTransport
import com.mapineda48.phonotrainer.core.network.api.ProbeKey
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import java.io.Closeable
import java.io.IOException
import java.net.InetAddress
import java.util.concurrent.atomic.AtomicBoolean
import javax.inject.Inject
import javax.inject.Singleton
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * The phone's door (docs/phone-link.md 5.2, 6.1, 6.4): one on the Wi-Fi and one on the USB network, while each is there
 * and somebody collects. Several may collect at once, such as a pairing beside the computers already paired: they
 * share the doors, and each gets the calls of its own keys.
 *
 * On each network one socket hears the probes. No port waits for connections until a probe has been answered, and then
 * it does for as long as that answer lasts, for that key and that address. Two computers, or a pairing and a session of
 * the same computer, therefore never get mixed up, and whoever looks for open ports finds none.
 *
 * Public only for `ConnectivitySeamsModule`, which has to be: nobody else makes one.
 */
@Singleton
class PhoneDoorway internal constructor(
  private val monitor: NetworkMonitor,
  private val tethering: UsbTethering,
  private val sockets: DoorSockets,
  private val broadcasts: BroadcastLocks,
  private val clock: Clock,
  private val scope: CoroutineScope,
  dispatcher: CoroutineDispatcher,
  private val time: TimeSource.WithComparableMarks,
  private val log: PhonoLog,
) : IncomingCalls {
  @Inject
  internal constructor(
    monitor: NetworkMonitor,
    tethering: UsbTethering,
    sockets: DoorSockets,
    broadcasts: BroadcastLocks,
    clock: Clock,
    @ApplicationScope scope: CoroutineScope,
    @DefaultDispatcher dispatcher: CoroutineDispatcher,
    log: PhonoLog,
  ) : this(monitor, tethering, sockets, broadcasts, clock, scope, dispatcher, TimeSource.Monotonic, log)

  /** The doors run one thing at a time, so what they remember needs no lock. */
  private val oneAtATime = dispatcher.limitedParallelism(1)
  private val seen = SeenProbes()
  private val openNetworks = MutableStateFlow<Set<DoorNetwork>>(emptySet())

  private val entrance = Mutex()

  @Volatile private var guests: List<Guest> = emptyList()
  private var doors: Job? = null

  /** The networks where the phone is listening now. */
  internal val open: StateFlow<Set<DoorNetwork>> = openNetworks.asStateFlow()

  override fun listen(keys: List<ProbeKey>): Flow<IncomingCall> = flow {
    val guest = Guest(keys)
    try {
      withContext(NonCancellable) { enter(guest) }
      for (arrival in guest.arrivals) emit(arrival.call)
    } finally {
      withContext(NonCancellable) { leave(guest) }
    }
  }

  private suspend fun enter(guest: Guest) = entrance.withLock {
    guests = guests + guest
    if (doors == null) doors = scope.launch(oneAtATime) { followNetworks() }
  }

  /** Returns when everything that was open for [guest] alone is closed. */
  private suspend fun leave(guest: Guest) = entrance.withLock {
    guests = guests - guest
    if (guests.isEmpty()) {
      doors?.cancelAndJoin()
      doors = null
    }
    guest.arrivals.cancel()
  }

  private suspend fun followNetworks() = coroutineScope {
    val doors = HashMap<DoorNetwork, Job>()
    combine(monitor.network, tethering.network) { home, usb -> setOfNotNull(usb, WifiNetwork.of(home)) }
      .distinctUntilChanged()
      .collect { networks ->
        (doors.keys - networks).forEach { gone -> doors.remove(gone)?.cancelAndJoin() }
        (networks - doors.keys).forEach { network -> doors[network] = launch { keepOpen(network) } }
      }
  }

  /** Opens the door of [network] again whenever it fails: Android kills sockets, and may be slow to let a port go. */
  private suspend fun keepOpen(network: DoorNetwork) {
    var failing = false
    try {
      while (true) {
        try {
          Door(network).serve {
            openNetworks.update { it + network }
            failing = false
          }
        } catch (e: IOException) {
          openNetworks.update { it - network }
          if (!failing) log.w("link.door_failed", e) { "${network.kind}" }
          failing = true
          delay(REOPEN_AFTER)
        }
      }
    } finally {
      openNetworks.update { it - network }
    }
  }

  /** The door of one network, from when its socket opens until it fails. */
  private inner class Door(private val network: DoorNetwork) {
    private val knocks = ArrayList<Knock>()

    /** Returns when the socket has been silent for so long that it may be dead: opening another one costs nothing. */
    suspend fun serve(opened: () -> Unit) = coroutineScope {
      sockets.hear(network).use { probes ->
        (if (network is WifiNetwork) broadcasts.hold() else Closeable {}).use {
          opened()
          var heard = 0
          while (true) {
            val datagram = probes.receive(SILENCE) ?: return@use
            answer(probes, datagram)
            // Whatever a stranger sends, this is all the work it gives; the system drops what does not fit meanwhile.
            if (++heard % BURST == 0) delay(REST)
          }
        }
      }
    }

    private suspend fun CoroutineScope.answer(probes: ProbeSocket, datagram: Heard) {
      if (datagram.bytes.size != LinkDatagrams.PROBE_BYTES || !network.holds(datagram.from.address)) return
      val (guest, key, probe) = recognize(datagram.bytes) ?: return
      try {
        val knock = knocks.find { it.isFor(guest, key, datagram.from.address) && it.isYoung() }
          ?: knock(guest, key, datagram.from.address)
          ?: return
        knock.answered()
        probes.answer(LinkDatagrams.here(probe, knock.port, key.bytes), datagram.from)
      } catch (e: IOException) {
        // The next probe tries again. If the socket is dead, reading from it says so.
        log.w("link.probe_unanswered", e) { "${network.kind}" }
      }
    }

    /** Whose probe this is, if it is fresh and was never seen. */
    private fun recognize(bytes: ByteArray): Triple<Guest, ProbeKey, LinkProbe>? {
      val now = clock.now()
      for (guest in guests) {
        for (key in guest.keys) {
          val probe = LinkDatagrams.readProbe(bytes, key.bytes, now) ?: continue
          return if (seen.isNew(probe, now)) Triple(guest, key, probe) else null
        }
      }
      return null
    }

    private suspend fun CoroutineScope.knock(guest: Guest, key: ProbeKey, from: InetAddress): Knock? {
      if (knocks.size >= MAX_KNOCKS) return null
      val socket = sockets.listen(network)
      val knock = Knock(guest, key, from, socket)
      knocks += knock
      val waiting = launch {
        try {
          knock.waitForCalls()
        } catch (e: IOException) {
          log.w("link.port_failed", e) { "${network.kind}" }
        } finally {
          knocks -= knock
        }
      }
      // Not in it: when the door closes at once, it never starts.
      waiting.invokeOnCompletion { socket.close() }
      return knock
    }

    /** A computer that has asked, and the port where it may call. */
    private inner class Knock(
      private val guest: Guest,
      private val key: ProbeKey,
      private val from: InetAddress,
      private val socket: CallSocket,
    ) {
      private val opened = time.markNow()
      private var until = opened

      val port: Int get() = socket.port

      fun isFor(guest: Guest, key: ProbeKey, from: InetAddress): Boolean =
        this.guest === guest && this.key === key && this.from == from

      /**
       * A computer that goes on asking has not got through. The port may be dead, because Android can kill it without
       * a word, so after a while the answer names another.
       */
      fun isYoung(): Boolean = opened.elapsedNow() < YOUNG

      fun answered() {
        until = time.markNow() + ANSWER_LASTS
      }

      suspend fun waitForCalls() {
        while (true) {
          val left = until - time.markNow()
          if (!left.isPositive() || guest !in guests) return
          // Not all of it at once: a dead port fails only when it is asked again.
          val connection = socket.accept(minOf(left, ASK_AGAIN)) ?: continue
          if (connection.from != from) {
            connection.close()
          } else {
            val call = IncomingCall(key.computer, AcceptedTransport(network.kind, connection))
            if (guest.arrivals.trySend(Arrival(call, connection)).isClosed) {
              connection.close()
              return
            }
          }
          delay(BETWEEN_CALLS)
        }
      }
    }
  }

  /** Somebody who collects, and the calls that wait for them. When there are too many the oldest is hung up on. */
  private class Guest(val keys: List<ProbeKey>) {
    val arrivals = Channel<Arrival>(MAX_WAITING, BufferOverflow.DROP_OLDEST) { it.connection.close() }
  }

  private class Arrival(val call: IncomingCall, val connection: Connection)

  private class AcceptedTransport(override val kind: TransportKind, private val connection: Connection) :
    LinkTransport {
    private val taken = AtomicBoolean()

    override suspend fun stream(): LinkStream {
      if (!taken.compareAndSet(false, true)) throw IOException("This connection has given its stream already.")
      return connection.stream()
    }
  }

  companion object {
    /** How long after an answer the computer may call (docs/phone-link.md 6.1). */
    val ANSWER_LASTS: Duration = 10.seconds

    /** How long a port is answered with before another takes its place. */
    val YOUNG: Duration = 5.seconds

    val ASK_AGAIN: Duration = 1.seconds

    /** How long after a failure a door is opened again. */
    val REOPEN_AFTER: Duration = 1.seconds

    /** How long a door hears nothing before its socket is changed for another. */
    val SILENCE: Duration = 1.minutes

    /** After [BURST] datagrams the door rests: 64 a second at most, where a computer sends one or two. */
    const val BURST = 32
    val REST: Duration = 500.milliseconds

    val BETWEEN_CALLS: Duration = 100.milliseconds

    /** Ports open at once on a network. Only who has a key gets one opened. */
    const val MAX_KNOCKS = 8

    /** Calls that nobody has taken yet. */
    const val MAX_WAITING = 4
  }
}
