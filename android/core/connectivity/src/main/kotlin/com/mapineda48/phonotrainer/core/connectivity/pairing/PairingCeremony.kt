package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.connectivity.linkWay
import com.mapineda48.phonotrainer.core.domain.model.AppError
import com.mapineda48.phonotrainer.core.domain.model.LinkWay
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import com.mapineda48.phonotrainer.core.domain.model.PairingStep
import com.mapineda48.phonotrainer.core.network.api.ApiResult
import com.mapineda48.phonotrainer.core.network.api.ExpectedComputer
import com.mapineda48.phonotrainer.core.network.api.IncomingCall
import com.mapineda48.phonotrainer.core.network.api.IncomingCalls
import com.mapineda48.phonotrainer.core.network.api.KeyPin
import com.mapineda48.phonotrainer.core.network.api.LinkFailure
import com.mapineda48.phonotrainer.core.network.api.LinkGrant
import com.mapineda48.phonotrainer.core.network.api.PairingLink
import com.mapineda48.phonotrainer.core.network.api.PairingLinks
import com.mapineda48.phonotrainer.core.network.api.PairingOpening
import com.mapineda48.phonotrainer.core.network.api.PhoneIdentity
import com.mapineda48.phonotrainer.core.network.api.ProbeKey
import com.mapineda48.phonotrainer.core.network.api.TransportKind
import java.io.IOException
import java.security.SecureRandom
import java.time.Duration
import javax.inject.Inject
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.catch
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.produceIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.withTimeoutOrNull

/** How a ceremony ended. */
internal sealed interface CeremonyEnd {
  /** The person confirmed on the computer, which has already stored this phone, and here if they were asked. */
  class Granted(val grant: LinkGrant, val computerPin: KeyPin, val over: LinkWay) : CeremonyEnd

  data class Failed(val reason: PairingFailure) : CeremonyEnd
}

/** The person with the phone, and what is known of the code, while a ceremony runs. */
internal interface PairingWitness {
  /** Told each step but the last. */
  suspend fun say(step: PairingStep)

  /** Waits for the answer to "Does the computer show these digits?". */
  suspend fun sameDigits(digits: String): Boolean

  /** From here on the code cannot be used again on this phone, however this ends. */
  fun sealOpened()
}

/**
 * The phone's side of the pairing (docs/phone-link.md 4.2), from the code to the computer's answer. It keeps nothing:
 * the key it shows is given to it, and what the computer grants is given back.
 *
 * A finished handshake is no acceptance: in TLS 1.3 the phone ends first, and a computer that does not want it hangs up
 * afterwards. The first thing that says so is its answer to the first step.
 *
 * With a typed code neither is a valid proof: whoever photographed the code can give one, and the computer on the desk
 * sees nothing. So the phone asks the person too, and without a yes it takes nothing that it was granted. The QR code
 * carries the computer's key, and needs no question.
 */
internal class PairingCeremony @Inject constructor(
  private val calls: IncomingCalls,
  private val links: PairingLinks,
  private val log: PhonoLog,
) {
  private val random = SecureRandom()

  /** Runs it with [phone], the key made for this computer. */
  suspend fun run(
    code: PairingCode,
    phone: PhoneIdentity,
    phoneName: String,
    witness: PairingWitness,
  ): CeremonyEnd = coroutineScope {
    val keys = PairingKeys(code.secret)
    var doorBroken = false
    // The door stays open until the end: the connection of a call may need it.
    val incoming = calls.listen(listOf(ProbeKey(computer = null, bytes = keys.probe)))
      // Nobody pairs from afar (4.1).
      .filter { it.computer == null && it.transport.kind != TransportKind.REMOTE }
      .catch { error ->
        if (error !is IOException) throw error
        log.w("pairing.door_broken", error)
        doorBroken = true
      }
      .produceIn(this)
    // Not a limit on the ceremony: a call that came in time may take what it needs.
    val waiting = launch { delay(CALL_WAIT.toMillis()) }
    try {
      witness.say(PairingStep.Listening)
      var wasCut = false
      while (true) {
        val call = select<IncomingCall?> {
          incoming.onReceiveCatching { it.getOrNull() }
          waiting.onJoin { null }
        } ?: break
        talk(call, code, keys, phone, phoneName, witness)?.let { return@coroutineScope it }
        wasCut = true
        witness.say(PairingStep.Listening)
      }
      CeremonyEnd.Failed(
        when {
          doorBroken -> PairingFailure.PHONE_FAILED
          wasCut -> PairingFailure.CUT_OFF
          else -> PairingFailure.NOTHING_CALLED
        },
      )
    } finally {
      waiting.cancel()
      incoming.cancel()
    }
  }

  /** Null when the call came to nothing before the computer said a word: it may call again. */
  private suspend fun talk(
    call: IncomingCall,
    code: PairingCode,
    keys: PairingKeys,
    phone: PhoneIdentity,
    phoneName: String,
    witness: PairingWitness,
  ): CeremonyEnd? = when (val opening = links.open(call.transport, phone, code.computer)) {
    is PairingOpening.Opened -> opening.link.use { link ->
      val asksHere = code.computer == ExpectedComputer.AnyKey
      twoSteps(link, call.transport.kind.linkWay, asksHere, keys, phoneName, witness)
    }
    is PairingOpening.Failed -> when (opening.reason) {
      LinkFailure.NO_STREAM, LinkFailure.TIMED_OUT, LinkFailure.HUNG_UP -> null
      LinkFailure.WRONG_KEY -> CeremonyEnd.Failed(PairingFailure.ANOTHER_COMPUTER)
      LinkFailure.INCOMPATIBLE, LinkFailure.WRONG_COMPUTER, LinkFailure.REVOKED, LinkFailure.REFUSED,
      LinkFailure.MALFORMED,
      -> CeremonyEnd.Failed(PairingFailure.INCOMPATIBLE)
    }
  }

  private suspend fun twoSteps(
    link: PairingLink,
    over: LinkWay,
    asksHere: Boolean,
    keys: PairingKeys,
    phoneName: String,
    witness: PairingWitness,
  ): CeremonyEnd? {
    witness.say(PairingStep.Checking)
    val nonce = ByteArray(PairingProofs.NONCE_BYTES).also(random::nextBytes)
    val challenge = when (val answer = link.start(PairingProofs.seal(nonce))) {
      is ApiResult.Ok -> answer.value
      is ApiResult.Refused -> return refused(answer)
      is ApiResult.Failed ->
        return if (answer.error == AppError.Computer.Malformed) CeremonyEnd.Failed(PairingFailure.INCOMPATIBLE) else null
    }
    val proofs = PairingProofs(keys, link.computerPin, link.phonePin, nonce, challenge.nonce)
    if (!proofs.isComputers(challenge.proof)) {
      log.w("pairing.computer_not_proved")
      return CeremonyEnd.Failed(PairingFailure.WRONG_CODE)
    }
    val digits = proofs.digits()
    witness.say(PairingStep.Comparing(digits, over, asksHere))
    witness.sealOpened()
    return coroutineScope {
      val granting = async { link.finish(nonce, proofs.ofPhone(), phoneName) }
      val confirming = if (asksHere) async { witness.sameDigits(digits) } else null
      try {
        // A no ends it at once. A yes, or no question at all, leaves it to the computer.
        val saidNo = confirming != null && select {
          confirming.onAwait { same -> !same }
          granting.onJoin { false }
        }
        if (saidNo) CeremonyEnd.Failed(PairingFailure.DIGITS_DIFFER) else endOf(granting.await(), confirming, link, over)
      } finally {
        granting.cancel()
        confirming?.cancel()
      }
    }
  }

  /** What the computer granted is taken only with the person's yes, if they were asked ([confirming]). */
  private suspend fun endOf(
    answer: ApiResult<LinkGrant>,
    confirming: Deferred<Boolean>?,
    link: PairingLink,
    over: LinkWay,
  ): CeremonyEnd = when (answer) {
    is ApiResult.Ok -> {
      val same = if (confirming == null) true else withTimeoutOrNull(CONFIRM_WITHIN.toMillis()) { confirming.await() }
      when (same) {
        true -> CeremonyEnd.Granted(answer.value, link.computerPin, over)
        false -> CeremonyEnd.Failed(PairingFailure.DIGITS_DIFFER)
        null -> CeremonyEnd.Failed(PairingFailure.NOT_CONFIRMED_HERE)
      }
    }
    is ApiResult.Refused -> refused(answer)
    is ApiResult.Failed -> CeremonyEnd.Failed(
      if (answer.error == AppError.Computer.Malformed) PairingFailure.INCOMPATIBLE else PairingFailure.CUT_OFF,
    )
  }

  /** The codes of `crates/link/src/answer.rs`. */
  private fun refused(answer: ApiResult.Refused): CeremonyEnd {
    log.w("pairing.refused") { "${answer.status} ${answer.code}" }
    return CeremonyEnd.Failed(
      when (answer.code) {
        "code_invalid" -> PairingFailure.WRONG_CODE
        "code_used" -> PairingFailure.CODE_USED
        "code_expired" -> PairingFailure.CODE_EXPIRED
        "code_locked" -> PairingFailure.TOO_MANY_TRIES
        "not_confirmed" -> PairingFailure.NOT_CONFIRMED
        "invalid_request", "unknown_route" -> PairingFailure.INCOMPATIBLE
        else -> PairingFailure.COMPUTER_FAILED
      },
    )
  }

  companion object {
    /**
     * How long the phone waits to be called. While it shows a code the computer looks for the phone every one or two
     * seconds (5.2, 6.1), so one that can reach it does so within a few. The rest is for a person who is still
     * plugging the cable in.
     */
    val CALL_WAIT: Duration = Duration.ofSeconds(45)

    /** What the person may take to answer on the phone, once the computer has granted the pairing (4.2). */
    val CONFIRM_WITHIN: Duration = Duration.ofSeconds(60)
  }
}
