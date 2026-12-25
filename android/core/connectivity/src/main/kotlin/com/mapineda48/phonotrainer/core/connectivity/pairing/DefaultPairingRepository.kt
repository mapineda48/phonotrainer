package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.mapineda48.phonotrainer.core.common.di.ApplicationScope
import com.mapineda48.phonotrainer.core.common.di.IoDispatcher
import com.mapineda48.phonotrainer.core.common.hash.Sha256
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.ConnectivityRules
import com.mapineda48.phonotrainer.core.connectivity.ConnectivitySession
import com.mapineda48.phonotrainer.core.connectivity.platform.ComputerWork
import com.mapineda48.phonotrainer.core.connectivity.status.DefaultComputerStatusRepository
import com.mapineda48.phonotrainer.core.connectivity.status.toPaired
import com.mapineda48.phonotrainer.core.datastore.pairing.LinkRecord
import com.mapineda48.phonotrainer.core.datastore.pairing.LinkStore
import com.mapineda48.phonotrainer.core.datastore.pairing.PairingRecord
import com.mapineda48.phonotrainer.core.datastore.pairing.PairingStore
import com.mapineda48.phonotrainer.core.domain.api.Clock
import com.mapineda48.phonotrainer.core.domain.api.PairingRepository
import com.mapineda48.phonotrainer.core.domain.api.SyncTrigger
import com.mapineda48.phonotrainer.core.domain.model.AppError
import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.ForgetResult
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.LinkWay
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import com.mapineda48.phonotrainer.core.domain.model.PairingStep
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.SyncReason
import com.mapineda48.phonotrainer.core.domain.model.UsbAnswer
import com.mapineda48.phonotrainer.core.domain.model.UsbQuestion
import com.mapineda48.phonotrainer.core.network.api.AllowedPeers
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ComputerClient
import com.mapineda48.phonotrainer.core.network.api.LinkSessions
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentities
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentityException
import com.mapineda48.phonotrainer.core.network.api.VerifiedPeers
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.ProviderException
import javax.inject.Inject
import javax.inject.Provider
import javax.inject.Singleton
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/**
 * [PairingRepository] over the link (docs/phone-link.md 3.6, 4.2, 5.4): it runs the [PairingCeremony] with a key made
 * for it, stores what comes of it in the place of any other pairing, and forgets it.
 *
 * Whatever way a pairing ends without a computer stored, its key is deleted. A process that is ended meanwhile cannot do
 * it, so the next one looks for such keys when it starts.
 *
 * What it still does for a pairing with the old application is to forget it, as that application needs it; synchronizing
 * with it goes on in the old client until that is removed (package A4).
 */
@Singleton
internal class DefaultPairingRepository @Inject constructor(
  private val ceremony: PairingCeremony,
  private val names: PhoneNames,
  private val identities: PhoneIdentities,
  private val sessions: LinkSessions,
  private val links: LinkStore,
  private val usb: UsbConsent,
  private val old: PairingStore,
  private val oldClient: ComputerClient,
  private val peers: AllowedPeers,
  private val verified: VerifiedPeers,
  private val status: DefaultComputerStatusRepository,
  private val syncTrigger: Provider<SyncTrigger>,
  private val work: ComputerWork,
  private val cleanup: ForgetCleanup,
  private val session: ConnectivitySession,
  private val clock: Clock,
  @ApplicationScope scope: CoroutineScope,
  @param:IoDispatcher private val io: CoroutineDispatcher,
  private val log: PhonoLog,
) : PairingRepository {
  /** One ceremony at a time: the next waits until the one before has left nothing behind. */
  private val onePairing = Mutex()

  /**
   * The codes this phone has sent its proof for, as hashes. Each time a phone opens its seal, somebody in the middle has
   * one chance in a million of showing the same digits on both sides, so a code gives them one (docs/phone-link.md 4.2).
   * Kept in memory: a code is worth nothing two minutes after it was shown.
   */
  private val spent = mutableSetOf<String>()

  /** The question on screen, if there is one. */
  private val asked = MutableStateFlow<Asked?>(null)

  init {
    scope.launch { onePairing.withLock { finishWhatWasCutShort() } }
  }

  override fun pair(code: String, phoneName: String): Flow<PairingStep> = flow {
    val read = PairingCode.read(code)
      ?: return@flow emit(PairingStep.Failed(PairingFailure.NOT_A_CODE, sameCodeMayServe = false))
    onePairing.withLock {
      val hash = Sha256.toHex(Sha256.digest(read.secret))
      if (hash in spent) {
        return@flow emit(PairingStep.Failed(PairingFailure.CODE_USED, sameCodeMayServe = false))
      }
      emit(pairOnce(read, hash, names.toSend(phoneName), ::emit))
    }
    // A screen collects this on the main thread, where Android forbids what a connection does even to close.
  }.flowOn(io)

  override fun answerDigits(digits: String, same: Boolean) {
    asked.value?.takeIf { it.digits == digits }?.answer?.complete(same)
  }

  /** The whole ceremony, up to its last step, which it returns. */
  private suspend fun pairOnce(
    code: PairingCode,
    hash: String,
    phoneName: String,
    say: suspend (PairingStep) -> Unit,
  ): PairingStep {
    val phone = try {
      identities.create()
    } catch (e: PhoneIdentityException) {
      log.e("pairing.no_key", e)
      return PairingStep.Failed(PairingFailure.PHONE_FAILED, sameCodeMayServe = true)
    }
    var stored: LinkRecord? = null
    try {
      val end = ceremony.run(code, phone, phoneName, Witness(say) { spent += hash })
      val failure = when (end) {
        is CeremonyEnd.Failed -> end.reason
        is CeremonyEnd.Granted -> {
          // Known here whatever happens next: a cancellation must not take the key of a computer that was stored.
          withContext(NonCancellable) { stored = store(end, phone, phoneName) }
          PairingFailure.PHONE_FAILED
        }
      }
      return stored?.let { PairingStep.Paired(it.toPaired()) }
        ?: PairingStep.Failed(failure, sameCodeMayServe = hash !in spent && failure !in NEEDS_ANOTHER_CODE)
    } finally {
      if (stored == null) withContext(NonCancellable) { deleteKey(phone.alias) }
    }
  }

  private class Asked(val digits: String) {
    val answer = CompletableDeferred<Boolean>()
  }

  private inner class Witness(
    private val tell: suspend (PairingStep) -> Unit,
    private val spend: () -> Unit,
  ) : PairingWitness {
    override suspend fun say(step: PairingStep) {
      // Before the screen shows it, so no answer comes too early.
      if (step is PairingStep.Comparing && step.asksHere) asked.value = Asked(step.digits)
      tell(step)
    }

    override suspend fun sameDigits(digits: String): Boolean {
      val question = asked.value?.takeIf { it.digits == digits } ?: return false
      return try {
        question.answer.await()
      } finally {
        asked.value = null
      }
    }

    override fun sealOpened() = spend()
  }

  /** Null when the phone could not store it. It is not left half-way: the computer already has this phone. */
  private suspend fun store(end: CeremonyEnd.Granted, phone: PhoneIdentity, phoneName: String): LinkRecord? =
    session.lock.withLock {
      val before = readLink()
      val replacesOld = readOld() != null
      val stored = try {
        links.save(
          grant = end.grant,
          computerPin = end.computerPin,
          keyAlias = phone.alias,
          deviceName = phoneName,
          pairedAt = clock.now(),
          overUsb = if (end.over == LinkWay.USB) UsbAnswer.YES else UsbAnswer.NOT_YET,
        )
      } catch (e: IOException) {
        log.e("pairing.not_stored", e)
        null
      } catch (e: ProviderException) {
        // The keystore could not encrypt the discovery key.
        log.e("pairing.not_sealed", e)
        null
      } catch (e: GeneralSecurityException) {
        log.e("pairing.not_sealed", e)
        null
      } ?: return@withLock null
      // Whatever was going on was with the computer before this one.
      sessions.close()
      before?.let { deleteKey(it.keyAlias) }
      if (replacesOld) leaveOldComputer()
      status.linked(stored)
      settle(stored.computerId, stored.libraryId)
      syncTrigger.get().request(SyncReason.PAIRED)
      stored
    }

  /** The clips on this phone go to the new computer, if they are of its library. */
  private suspend fun settle(computer: ServerId, library: LibraryId) {
    try {
      cleanup.handOver(computer, library)
      links.markSettled()
    } catch (e: CancellationException) {
      throw e
    } catch (e: IOException) {
      log.e("pairing.not_settled", e)
    } catch (e: RuntimeException) {
      log.e("pairing.not_settled", e)
    }
  }

  /** The system may end the process at any moment: then keys of no use are left, or clips of another computer. */
  private suspend fun finishWhatWasCutShort() {
    val link = try {
      links.current()
    } catch (e: IOException) {
      // Without knowing which key is in use, none is deleted.
      log.w("pairing.unreadable", e)
      return
    }
    ignoringKeystore { identities.deleteAllBut(link?.keyAlias) }
    if (link != null && !link.settled) settle(link.computerId, link.libraryId)
  }

  override val usbQuestion: StateFlow<UsbQuestion?> = usb.question

  override suspend fun answerUsb(synchronize: Boolean, askEveryTime: Boolean) = keepingAnswer {
    usb.answer(synchronize, askEveryTime)
  }

  override suspend fun setUsbAnswer(answer: UsbAnswer) = keepingAnswer { usb.set(answer) }

  /** An answer that could not be stored holds while the cable is connected; the phone asks again the next time. */
  private suspend fun keepingAnswer(change: suspend () -> Unit) = try {
    change()
  } catch (e: IOException) {
    log.w("pairing.usb_answer_not_stored", e)
  }

  /**
   * "Forget this computer" (docs/phone-link.md 3.6, spec 7.9, F-22): the pairing and its key are deleted, the unique
   * works cancelled, and the library database updated ([ForgetCleanup]). Clips and waiting requests stay.
   */
  override suspend fun forget(): ForgetResult = withContext(io) { session.lock.withLock { forgetNow() } }

  private suspend fun forgetNow(): ForgetResult {
    val link = readLink()
    val oldRecord = readOld()
    // The computer is told while it listens and never later (3.6): the key is deleted right after. Over the link this
    // is `DELETE /api/phone/devices/self`, which comes with the client of the sessions.
    if (link == null && oldRecord != null) tellOldComputer()
    try {
      if (link != null) links.clear() else old.clear()
    } catch (e: IOException) {
      log.w("connectivity.forget_failed", e)
      return ForgetResult.Failed(AppError.Storage.Io)
    }
    sessions.close()
    link?.let { deleteKey(it.keyAlias) }
    peers.setCurrent(null)
    verified.reset()
    status.forgotten()
    work.cancelAll()
    (link?.computerId ?: oldRecord?.serverId)?.let { forgetIn(it) }
    return ForgetResult.Forgotten
  }

  private suspend fun forgetIn(computer: ServerId) {
    try {
      cleanup.forget(computer)
    } catch (e: CancellationException) {
      throw e
    } catch (e: RuntimeException) {
      log.e("connectivity.forget_cleanup_failed", e)
    }
  }

  // --- a pairing with the old application -----------------------------------------------------------------------------

  /** Its client stops: no current address, and nothing verified. Its record and its token went with the new pairing. */
  private fun leaveOldComputer() {
    peers.setCurrent(null)
    verified.reset()
    work.cancelAll()
  }

  private suspend fun tellOldComputer() {
    if (status.status.value !is ComputerStatus.Connected) return
    val unpaired = withTimeoutOrNull(ConnectivityRules.UNPAIR_LIMIT.toMillis()) { oldClient.unpairSelf() }
    if (unpaired !is ApiResult.Ok) log.i { "unpair not confirmed; the computer keeps this phone until revoked there" }
  }

  private suspend fun readLink(): LinkRecord? = orNull { links.current() }

  private suspend fun readOld(): PairingRecord? = orNull { old.current() }

  private suspend fun <T> orNull(read: suspend () -> T?): T? = try {
    read()
  } catch (e: IOException) {
    log.w("connectivity.pairing_unreadable", e)
    null
  }

  private suspend fun deleteKey(alias: String) = ignoringKeystore { identities.delete(alias) }

  /** A key that cannot be deleted is of no use to anybody, and the next start tries again. */
  private suspend fun ignoringKeystore(change: suspend () -> Unit) = try {
    change()
  } catch (e: GeneralSecurityException) {
    log.w("pairing.key_not_deleted", e)
  } catch (e: ProviderException) {
    log.w("pairing.key_not_deleted", e)
  }

  private companion object {
    /** Those after which the code on the computer is another, or none. The rest can be tried again with the same one. */
    val NEEDS_ANOTHER_CODE = setOf(
      PairingFailure.NOT_A_CODE, PairingFailure.WRONG_CODE, PairingFailure.CODE_USED, PairingFailure.CODE_EXPIRED,
      PairingFailure.TOO_MANY_TRIES, PairingFailure.NOT_CONFIRMED, PairingFailure.DIGITS_DIFFER,
      PairingFailure.NOT_CONFIRMED_HERE, PairingFailure.ANOTHER_COMPUTER, PairingFailure.INCOMPATIBLE,
    )
  }
}
