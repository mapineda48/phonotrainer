package com.mapineda48.phonotrainer.feature.connect

import android.content.res.Resources
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure

/** Why nothing was connected, and what to do about it: always something the person can do. */
internal data class FailureWords(val title: String, val body: String)

internal object ConnectCopy {
  /**
   * The words of a pairing that failed. When the code is of no more use, whatever the reason, they end by saying how to
   * get another.
   */
  fun failure(failed: ConnectStage.Failed, resources: Resources): FailureWords {
    val (title, body) = when (failed.reason) {
      PairingFailure.NOT_A_CODE -> R.string.connect_failed_not_a_code to R.string.connect_failed_not_a_code_body
      PairingFailure.WRONG_CODE -> R.string.connect_failed_wrong_code to R.string.connect_failed_wrong_code_body
      PairingFailure.CODE_USED -> R.string.connect_failed_used to R.string.connect_failed_used_body
      PairingFailure.CODE_EXPIRED -> R.string.connect_failed_expired to R.string.connect_failed_expired_body
      PairingFailure.TOO_MANY_TRIES -> R.string.connect_failed_locked to R.string.connect_failed_locked_body
      PairingFailure.NOT_CONFIRMED -> R.string.connect_failed_not_confirmed to R.string.connect_failed_not_confirmed_body
      PairingFailure.DIGITS_DIFFER -> R.string.connect_failed_digits to R.string.connect_failed_digits_body
      PairingFailure.NOT_CONFIRMED_HERE -> R.string.connect_failed_no_answer to R.string.connect_failed_no_answer_body
      PairingFailure.ANOTHER_COMPUTER -> R.string.connect_failed_another to R.string.connect_failed_another_body
      PairingFailure.NOTHING_CALLED -> R.string.connect_failed_silence to R.string.connect_failed_silence_body
      PairingFailure.CUT_OFF -> R.string.connect_failed_cut to R.string.connect_failed_cut_body
      PairingFailure.INCOMPATIBLE -> R.string.connect_failed_incompatible to R.string.connect_failed_incompatible_body
      PairingFailure.COMPUTER_FAILED -> R.string.connect_failed_computer to R.string.connect_failed_computer_body
      PairingFailure.PHONE_FAILED -> R.string.connect_failed_phone to R.string.connect_failed_phone_body
    }
    val parts = listOfNotNull(body, R.string.connect_failed_new_code.takeUnless { failed.sameCodeMayServe })
    return FailureWords(resources.getString(title), parts.joinToString(" ") { resources.getString(it) })
  }
}
