package com.mapineda48.phonotrainer.core.domain.api

import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.ConnectionDiagnostics
import com.mapineda48.phonotrainer.core.domain.model.ForgetResult
import com.mapineda48.phonotrainer.core.domain.model.PairedComputer
import com.mapineda48.phonotrainer.core.domain.model.PairingStep
import com.mapineda48.phonotrainer.core.domain.model.UsbAnswer
import com.mapineda48.phonotrainer.core.domain.model.UsbQuestion
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow

// :core:connectivity (WP-07), architecture 3.4 and 6.

interface ComputerStatusRepository {
  val status: StateFlow<ComputerStatus>

  /** Name, server id, device name, last seen, last sync. */
  val paired: StateFlow<PairedComputer?>

  val backgroundRestricted: StateFlow<Boolean>

  /** Address, this phone's address, short id, API version, last probe. */
  val diagnostics: StateFlow<ConnectionDiagnostics>

  suspend fun checkNow(): ComputerStatus
}

/** The computer this phone belongs to (docs/phone-link.md 4). Which one it is: [ComputerStatusRepository.paired]. */
interface PairingRepository {
  /**
   * Pairs with the computer that shows [code], which is the text of its QR code or what the person typed, in any case
   * and with or without dashes. [phoneName] is how the computer will list this phone.
   *
   * Collecting runs it, once at a time; it ends after [PairingStep.Paired] or [PairingStep.Failed]. Cancelling it
   * leaves nothing behind. The computer paired until then, if there was one, stays until the new one is stored.
   *
   * A name the computer would refuse or cut is sent as the computer would leave it, and one without letters is replaced
   * by the phone's model.
   */
  fun pair(code: String, phoneName: String): Flow<PairingStep>

  /**
   * The answer to "Does the computer show [digits]?", when [PairingStep.Comparing] asks it. Nothing happens if those
   * are no longer the digits of the pairing in progress.
   */
  fun answerDigits(digits: String, same: Boolean)

  /**
   * The question of the first time the computer calls over USB (docs/phone-link.md 5.4), while it waits for an answer.
   * Until then the phone asks nothing of the computer over that session.
   */
  val usbQuestion: StateFlow<UsbQuestion?>

  /** The answer to [usbQuestion]. "Not now" ([synchronize] false) is only for this time. */
  suspend fun answerUsb(synchronize: Boolean, askEveryTime: Boolean)

  /** Gives or takes back the answer in Settings, without a question. */
  suspend fun setUsbAnswer(answer: UsbAnswer)

  suspend fun forget(): ForgetResult
}

/** Job channel → probe state machine. */
interface ChannelLiveness {
  fun channelAlive()

  fun channelLost()
}
