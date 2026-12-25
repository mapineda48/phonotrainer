package com.mapineda48.phonotrainer.core.connectivity.support

import com.mapineda48.phonotrainer.core.connectivity.pairing.PairingCeremony
import com.mapineda48.phonotrainer.core.datastore.pairing.LinkRecord
import com.mapineda48.phonotrainer.core.datastore.pairing.LinkStore
import com.mapineda48.phonotrainer.core.domain.model.PairingStep
import com.mapineda48.phonotrainer.core.domain.model.UsbAnswer
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkGrant
import com.mapineda48.phonotrainer.core.network.api.LinkHello
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import com.mapineda48.phonotrainer.core.testing.link.ComputerPairing
import com.mapineda48.phonotrainer.core.testing.link.PairingCaller
import com.mapineda48.phonotrainer.core.testing.link.SoftwareIdentity
import java.io.IOException
import java.time.Instant
import kotlin.coroutines.ContinuationInterceptor
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

/** [LinkStore] in memory, in the same "file" as [old]: storing one pairing takes the other away. */
internal class InMemoryLinkStore(private val old: InMemoryPairingStore) : LinkStore {
  private var secret: ByteArray? = null
  override val link = MutableStateFlow<LinkRecord?>(null)
  val value: LinkRecord? get() = link.value
  var failWrites = false

  /** Where [clear] was called. */
  var clearedOn: ContinuationInterceptor? = null

  /** What a wiped keystore does when something has to be encrypted. */
  var sealing: () -> Unit = {}

  override suspend fun current(): LinkRecord? = link.value

  override suspend fun save(
    grant: LinkGrant,
    computerPin: KeyPin,
    keyAlias: String,
    deviceName: String,
    pairedAt: Instant,
    overUsb: UsbAnswer,
  ): LinkRecord {
    sealing()
    if (failWrites) throw IOException("disk full")
    val record = LinkRecord(
      grant.computerId, grant.name, grant.libraryId, grant.deviceId, deviceName, computerPin, keyAlias, pairedAt,
      lastSeen = null, apiVersion = null, capabilities = null, overUsb, settled = false,
    )
    old.remove()
    secret = grant.discoveryKey.copyOf()
    link.value = record
    return record
  }

  override suspend fun discoveryKey(): ByteArray? = secret?.copyOf()

  override suspend fun recordSeen(at: Instant, hello: LinkHello) = edit {
    if (it.computerId != hello.computerId) return@edit it
    it.copy(lastSeen = at, apiVersion = hello.apiVersion, capabilities = hello.capabilities)
  }

  override suspend fun setOverUsb(answer: UsbAnswer) = edit { it.copy(overUsb = answer) }

  override suspend fun markSettled() = edit { it.copy(settled = true) }

  override suspend fun clear() {
    clearedOn = currentCoroutineContext()[ContinuationInterceptor]
    if (failWrites) throw IOException("disk full")
    link.value = null
    secret = null
  }

  private fun edit(change: (LinkRecord) -> LinkRecord) {
    if (failWrites) throw IOException("disk full")
    link.update { it?.let(change) }
  }
}

/** The computer on the desk shows a new code. */
internal fun codeOnTheDesk(
  pin: KeyPin = SoftwareIdentity.create("desk").pin,
  grant: ComputerPairing.Grant = ComputerPairing.Grant(),
): ComputerPairing = ComputerPairing(pin, grant = { grant })

/** The computer that shows this code calls the phone. */
internal fun Harness.calls(
  pairing: ComputerPairing,
  over: TransportKind = TransportKind.WIFI,
  change: PairingCaller.() -> Unit = {},
): PairingCaller = PairingCaller(pairing, over).apply(change).also { calls.call(pairing.probeKey, it) }

/** Pairs from the QR code of a computer that grants [grant], and says how it ended. */
internal suspend fun Harness.pairNow(
  grant: ComputerPairing.Grant = ComputerPairing.Grant(),
  over: TransportKind = TransportKind.WIFI,
): PairingStep {
  val desk = codeOnTheDesk(grant = grant)
  calls(desk, over)
  var last: PairingStep? = null
  pairing.pair(desk.scanned, "Pixel 9").collect { last = it }
  return checkNotNull(last)
}

/** Longer than a phone waits to be called. */
internal val PAST_THE_WAIT = PairingCeremony.CALL_WAIT.plusSeconds(1).toMillis()
