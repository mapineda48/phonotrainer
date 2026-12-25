package com.mapineda48.phonotrainer.core.connectivity.status

import com.mapineda48.phonotrainer.core.common.di.ApplicationScope
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.ComputerNames
import com.mapineda48.phonotrainer.core.connectivity.ConnectivityRules
import com.mapineda48.phonotrainer.core.connectivity.linkWay
import com.mapineda48.phonotrainer.core.connectivity.onHomeNetwork
import com.mapineda48.phonotrainer.core.connectivity.platform.AppForeground
import com.mapineda48.phonotrainer.core.connectivity.platform.BackgroundRestrictionMonitor
import com.mapineda48.phonotrainer.core.datastore.pairing.LinkRecord
import com.mapineda48.phonotrainer.core.datastore.pairing.LinkStore
import com.mapineda48.phonotrainer.core.datastore.pairing.PairingRecord
import com.mapineda48.phonotrainer.core.datastore.pairing.PairingStore
import com.mapineda48.phonotrainer.core.domain.api.ChannelLiveness
import com.mapineda48.phonotrainer.core.domain.api.Clock
import com.mapineda48.phonotrainer.core.domain.api.ComputerStatusRepository
import com.mapineda48.phonotrainer.core.domain.api.DecoderCapabilities
import com.mapineda48.phonotrainer.core.domain.api.RequestRepository
import com.mapineda48.phonotrainer.core.domain.api.SyncController
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.ConnectionDiagnostics
import com.mapineda48.phonotrainer.core.domain.model.DecoderInfo
import com.mapineda48.phonotrainer.core.domain.model.NetworkSnapshot
import com.mapineda48.phonotrainer.core.domain.model.PairedComputer
import com.mapineda48.phonotrainer.core.domain.model.RequestCounts
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.SyncState
import com.mapineda48.phonotrainer.core.domain.model.remote.ComputerHealth
import com.mapineda48.phonotrainer.core.domain.spi.NetworkMonitor
import com.mapineda48.phonotrainer.core.network.api.LinkSession
import com.mapineda48.phonotrainer.core.network.api.LinkSessions
import java.io.IOException
import java.time.Instant
import javax.inject.Inject
import javax.inject.Provider
import javax.inject.Singleton
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

/**
 * [ComputerStatusRepository] (architecture 6.2): the probe state machine fed by the network monitor, the pairing store,
 * the app's foreground state, what is pending and the job channel, plus the pairing as the learner sees it (with its
 * "Last synced" time from the sync engine, [SyncController.lastListing]) and the facts of Connection details. It starts
 * with the process (its first injection) and runs in the application scope.
 *
 * A pairing over the link ([LinkStore]) takes the place of all that, and its status is only whether there is a session:
 * the phone probes nothing, because the computer is the one that calls (docs/phone-link.md 6.1). The state machine then
 * has no computer, and rests.
 *
 * Other cores' repositories are read through providers, after construction: `:core:requests` and `:core:sync` read
 * this repository too, so a direct dependency would be a cycle.
 */
@Singleton
internal class DefaultComputerStatusRepository @Inject constructor(
  private val engine: StatusEngine,
  private val store: PairingStore,
  private val links: LinkStore,
  private val sessions: LinkSessions,
  private val clock: Clock,
  private val monitor: NetworkMonitor,
  private val appForeground: AppForeground,
  private val background: BackgroundRestrictionMonitor,
  private val requests: Provider<RequestRepository>,
  private val sync: Provider<SyncController>,
  private val decoderCapabilities: Provider<DecoderCapabilities>,
  @param:ApplicationScope private val scope: CoroutineScope,
  private val log: PhonoLog,
) : ComputerStatusRepository {
  private val record = MutableStateFlow<PairingRecord?>(null)
  private val link = MutableStateFlow<LinkRecord?>(null)
  private val pairedState = MutableStateFlow<PairedComputer?>(null)

  /** What [pairedState] is made of, changed together under [pairedLock] so neither change can undo the other. */
  private val pairedLock = Any()
  private var pairing: PairedComputer? = null
  private var linked: PairedComputer? = null
  private var lastListing: LastListing? = null

  private val pending: StateFlow<Pending> = combine(
    deferred(PENDING_UNKNOWN) { requests.get().counts() }.onStart { emit(RequestCounts(0, 0, 0, 0)) },
    deferred(PENDING_UNKNOWN) { sync.get().state }.onStart { emit(SyncState.Idle) },
  ) { counts, syncState ->
    Pending(counts.waiting, counts.onComputer, (syncState as? SyncState.Active)?.bringing ?: 0)
  }.distinctUntilChanged().stateIn(scope, SharingStarted.Eagerly, Pending())
  private val decoders: List<DecoderInfo> by lazy {
    try {
      decoderCapabilities.get().summary()
    } catch (e: RuntimeException) {
      log.w("connectivity.decoders_unknown", e)
      emptyList()
    }
  }

  override val status: StateFlow<ComputerStatus> = combine(engine.status, link, sessions.current) { probed, link, session ->
    link?.statusWith(session) ?: probed
  }.stateIn(scope, SharingStarted.Eagerly, engine.status.value)

  override val paired: StateFlow<PairedComputer?> = pairedState.asStateFlow()

  override val backgroundRestricted: StateFlow<Boolean> = background.restricted

  override val diagnostics: StateFlow<ConnectionDiagnostics> = combine(
    engine.state,
    combine(record, link, ::Pair),
    monitor.network,
    background.restricted,
    pending,
  ) { machine, (stored, link), network, restricted, pending ->
    diagnosticsOf(machine, stored, link, network, restricted, pending)
  }.stateIn(scope, SharingStarted.Eagerly, diagnosticsOf(MachineState(), null, null, monitor.network.value, false, Pending()))

  init {
    engine.start()
    scope.launch { monitor.network.collect { engine.submit(MachineInput.Network(it)) } }
    scope.launch {
      store.pairing
        .catch { error ->
          if (error is CancellationException) throw error
          log.w("connectivity.pairing_unreadable", error)
          emit(null)
        }
        .collect { stored ->
          record.value = stored
          publishPairing(stored?.toPaired())
          engine.submit(MachineInput.Pairing(stored?.toTarget(), stored?.lastSeen))
        }
    }
    scope.launch {
      links.link
        .catch { error ->
          if (error is CancellationException) throw error
          log.w("connectivity.pairing_unreadable", error)
          emit(null)
        }
        .collect(::publishLink)
    }
    scope.launch { recordSessions() }
    scope.launch {
      deferred(LAST_SYNC_UNKNOWN) { sync.get().listings() }.distinctUntilChanged().collect { publishListing(it) }
    }
    scope.launch {
      appForeground.foreground.collect { foreground ->
        if (foreground) background.refresh()
        engine.submit(MachineInput.Foreground(foreground))
      }
    }
    scope.launch {
      pending.map { it.any }.distinctUntilChanged().collect { engine.submit(MachineInput.Pending(it)) }
    }
    background.refresh()
  }

  /** Over the link there is nothing to probe: the status is what it is until the computer calls. */
  override suspend fun checkNow(): ComputerStatus = if (link.value == null) engine.checkNow() else status.value

  /** A pairing over the link was stored: known at once, before the store's change arrives. */
  fun linked(stored: LinkRecord) {
    record.value = null
    engine.submit(MachineInput.Pairing(null, null))
    publishPairing(null)
    publishLink(stored)
  }

  /** "Last seen" is when the last session ended, or began if the process ended with it. */
  private suspend fun recordSessions() {
    var last: LinkSession? = null
    sessions.current.collect { session ->
      listOfNotNull(last, session).distinct().forEach { seen(it) }
      last = session
    }
  }

  private suspend fun seen(session: LinkSession) {
    try {
      links.recordSeen(clock.now(), session.hello)
    } catch (e: IOException) {
      log.w("connectivity.last_seen_not_stored", e)
    }
  }

  /** Pairing (or a new address) verified the computer and its `health`: `Connected` now (architecture 6.3). */
  fun adopt(target: ProbeTarget, health: ComputerHealth, computer: PairedComputer) {
    publishPairing(computer)
    engine.submit(MachineInput.Adopted(target, health))
  }

  /** "Forget this computer" removed the pairing: `NotConnected` at once, before the store's change arrives. */
  fun forgotten() {
    publishPairing(null)
    publishLink(null)
    record.value = null
    engine.submit(MachineInput.Pairing(null, null))
  }

  /** Probe again soon, without waiting for the answer (after pairing or a new address that did not settle it). */
  fun checkLater() = engine.submit(MachineInput.CheckNow)

  fun channelAlive() = engine.submit(MachineInput.ChannelAlive)

  fun channelLost() = engine.submit(MachineInput.ChannelLost)

  /** What is pending (spec 7.5: the 30 s interval) and its counts for Connection details. */
  private data class Pending(val waiting: Int = 0, val onComputer: Int = 0, val wanted: Int = 0) {
    val any: Boolean get() = waiting > 0 || onComputer > 0 || wanted > 0
  }

  /** The pairing as stored or adopted (or none), shown with the last listing known. */
  private fun publishPairing(computer: PairedComputer?) = synchronized(pairedLock) {
    pairing = computer
    pairedState.value = (linked ?: pairing)?.syncedAt(lastListing)
  }

  private fun publishLink(stored: LinkRecord?) = synchronized(pairedLock) {
    link.value = stored
    linked = stored?.toPaired()
    pairedState.value = (linked ?: pairing)?.syncedAt(lastListing)
  }

  /** The sync engine's last complete listing ([listing], null before the first): "Last synced" (F-21, F-22). */
  private fun publishListing(listing: LastListing?) = synchronized(pairedLock) {
    lastListing = listing
    pairedState.value = (linked ?: pairing)?.syncedAt(listing)
  }

  /**
   * Read only once collected, so the other cores are created after this repository, never during its creation. A
   * source that fails is logged as [event] and ends; what it gave before stays.
   */
  private fun <T> deferred(event: String, source: () -> Flow<T>): Flow<T> = flow { emitAll(source()) }.catch { error ->
    if (error is CancellationException) throw error
    log.w(event, error)
  }

  private fun diagnosticsOf(
    machine: MachineState,
    stored: PairingRecord?,
    link: LinkRecord?,
    network: NetworkSnapshot,
    restricted: Boolean,
    pending: Pending,
  ): ConnectionDiagnostics = ConnectionDiagnostics(
    address = stored?.address,
    shortServerId = (link?.computerId ?: stored?.serverId)?.value?.take(ConnectivityRules.SHORT_ID_CHARS),
    apiVersion = if (link != null) link.apiVersion else stored?.apiVersion,
    lastProbe = machine.lastProbe ?: stored?.lastProbe,
    lastProbeAt = machine.lastProbeAt ?: stored?.lastProbeAt,
    addressChangedAt = stored?.addressChangedAt,
    waitingRequests = pending.waiting,
    requestsOnComputer = pending.onComputer,
    wantedDownloads = pending.wanted,
    backgroundRestricted = restricted,
    decoders = if (stored == null && link == null && machine.target == null) emptyList() else decoders,
    phoneAddress = network.ipv4.takeIf { network.onHomeNetwork },
  )

  private companion object {
    const val PENDING_UNKNOWN = "connectivity.pending_unknown"
    const val LAST_SYNC_UNKNOWN = "connectivity.last_sync_unknown"
  }
}

/** The stored name was cleaned when it was stored; it is cleaned again on the way out ([ComputerNames]). */
internal fun PairingRecord.toTarget(): ProbeTarget =
  ProbeTarget(serverId, ComputerNames.clean(serverName), deviceId, address)

/**
 * A complete listing the sync engine reconciled: [at], and the computer it came from, [serverId], when the engine
 * says (null: a `SyncController` that gives only the time, [SyncController.lastSynced]).
 */
internal data class LastListing(val serverId: ServerId?, val at: Instant)

/**
 * The sync engine's listings as "Last synced" reads them: [SyncController.lastListing], which names the listing's
 * computer (CR-SYNC-LISTING); a `SyncController` that does not implement it gives only [SyncController.lastSynced],
 * whose computer is not said.
 */
internal fun SyncController.listings(): Flow<LastListing?> = combine(lastListing, lastSynced) { listing, at ->
  listing?.let { LastListing(it.serverId, it.at) } ?: at?.let { LastListing(null, it) }
}

/**
 * This pairing with its "Last synced" time: when the sync engine last reconciled a complete listing of this computer
 * (CR-WP08-1, architecture 3.4). A listing that names its computer counts when it is this computer's, however old
 * ("Connect again" with the same computer keeps its time), and never when it is another's, however recent (a pass for
 * a forgotten computer that ends after this pairing). A listing that does not name it counts only from the pairing on:
 * an older one belongs to an earlier pairing, perhaps with another computer (forgetting a computer keeps the engine's
 * record).
 */
internal fun PairedComputer.syncedAt(listing: LastListing?): PairedComputer = copy(
  lastSync = listing?.takeIf { it.serverId?.let { from -> from == serverId } ?: !it.at.isBefore(pairedAt) }?.at,
)

/** Connected this way, or waiting for the computer to call (docs/phone-link.md 8). */
private fun LinkRecord.statusWith(session: LinkSession?): ComputerStatus {
  val shown = ComputerNames.clean(name)
  if (session == null || session.hello.computerId != computerId) return ComputerStatus.Waiting(shown, lastSeen)
  return ComputerStatus.Connected(shown, analyzing = 0, inLine = 0, lowOnSpace = false, over = session.transport.linkWay)
}

/** The pairing as stored, with no sync time: the repository adds it ([syncedAt]). */
internal fun LinkRecord.toPaired(): PairedComputer = PairedComputer(
  serverId = computerId,
  name = ComputerNames.clean(name),
  deviceId = deviceId,
  deviceName = deviceName,
  libraryId = libraryId,
  pairedAt = pairedAt,
  lastSeen = lastSeen,
  lastSync = null,
  apiVersion = apiVersion,
  capabilities = capabilities,
  overUsb = overUsb,
)

/** A pairing with the old application: it is explained, and made again (docs/phone-link.md 3.6). */
internal fun PairingRecord.toPaired(): PairedComputer = PairedComputer(
  serverId = serverId,
  name = ComputerNames.clean(serverName),
  deviceId = deviceId,
  deviceName = deviceName,
  libraryId = libraryId,
  pairedAt = pairedAt,
  lastSeen = lastSeen,
  lastSync = null,
  apiVersion = apiVersion,
  capabilities = capabilities,
  outdated = true,
)

/** [ChannelLiveness] (architecture 5.5): the job channel's pongs feed the state machine. */
internal class MachineChannelLiveness @Inject constructor(
  private val status: DefaultComputerStatusRepository,
) : ChannelLiveness {
  override fun channelAlive() = status.channelAlive()

  override fun channelLost() = status.channelLost()
}
