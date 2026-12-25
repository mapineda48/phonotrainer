package com.mapineda48.phonotrainer.feature.connect

import androidx.compose.runtime.Immutable
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import com.mapineda48.phonotrainer.core.domain.model.LinkWay
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import com.mapineda48.phonotrainer.core.navigation.ConnectMode

/** Where the person is in connecting this phone to a computer (docs/phone-link.md 4.2). */
@Immutable
internal sealed interface ConnectStage {
  /** What to do on the computer, and the code it shows, typed here. */
  data object Code : ConnectStage

  /** The phone waits for the computer to call it, and nothing has yet. */
  data object Listening : ConnectStage

  /** Something called: the phone finds out whether it is the computer that shows the code. */
  data object Checking : ConnectStage

  /**
   * Both screens show [digits]. The person confirms on the computer, and here too if [asksHere]; [saidYes] once they
   * did here and the computer has not answered yet.
   */
  data class Comparing(
    val digits: String,
    val over: LinkWay,
    val asksHere: Boolean,
    val saidYes: Boolean = false,
  ) : ConnectStage

  data class Connected(val name: String) : ConnectStage

  data class Failed(val reason: PairingFailure, val sameCodeMayServe: Boolean) : ConnectStage
}

/** Everything Connect shows (P-06). */
@Immutable
internal data class ConnectUiState(
  val mode: ConnectMode,
  val stage: ConnectStage = ConnectStage.Code,
  /** The computer this phone is connected to now, which a new one replaces; [outdated] if with the old application. */
  val pairedName: String? = null,
  val outdated: Boolean = false,
  /** What was typed, without its dashes ([PairingCodeInput.clean]). */
  val code: String = "",
  val phoneName: String = "",
) {
  val canConnect: Boolean
    get() = stage == ConnectStage.Code && code.length == PairingCodeInput.LENGTH

  companion object {
    /** The computer takes no more. */
    const val NAME_MAX = 60
  }
}

/** The code as the person types it: 16 letters and numbers, which the computer shows in groups of four. */
internal object PairingCodeInput {
  const val LENGTH = 16
  const val GROUP = 4
  private const val ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"

  /** The numbers that a code never has, for the letters they are mistaken for. */
  private val LOOKALIKES = mapOf('0' to 'O', '1' to 'I', '8' to 'B')

  /** [text] as typed or pasted, with dashes, spaces and lower case or without. */
  fun clean(text: String): String =
    text.uppercase().map { LOOKALIKES[it] ?: it }.filter { it in ALPHABET }.take(LENGTH).joinToString("")

  /** Shows the dashes between the groups; they are not part of what is typed. */
  val dashes = VisualTransformation { text ->
    TransformedText(AnnotatedString(text.text.chunked(GROUP).joinToString("-")), Dashes(text.length))
  }

  private class Dashes(private val length: Int) : OffsetMapping {
    override fun originalToTransformed(offset: Int): Int = offset + dashesBefore(offset)

    override fun transformedToOriginal(offset: Int): Int = (offset - offset / (GROUP + 1)).coerceIn(0, length)

    /** The one after a full group is there only once the next begins. */
    private fun dashesBefore(offset: Int): Int = if (offset == 0) 0 else minOf(offset, length - 1) / GROUP
  }
}
