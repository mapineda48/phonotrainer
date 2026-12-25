package com.mapineda48.phonotrainer.feature.connect

import androidx.compose.ui.text.AnnotatedString
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** The rules of Connect that need no screen: the code as it is typed, and the words of every pairing that failed. */
@RunWith(RobolectricTestRunner::class)
class ConnectRulesTest {
  private val resources = RuntimeEnvironment.getApplication().resources

  @Test
  fun aCodeIsTheSameHoweverItIsWritten() {
    listOf("ABCDEFGHIJKLMNOP", "ABCD-EFGH-IJKL-MNOP", "abcd efgh ijkl mnop", " abcd\u2013efgh\u2013ijkl\u2013mnop\n").forEach {
      assertThat(PairingCodeInput.clean(it)).isEqualTo("ABCDEFGHIJKLMNOP")
    }
    assertThat(PairingCodeInput.clean("ABCD-EFGH-IJKL-MNOP-QRST")).isEqualTo("ABCDEFGHIJKLMNOP")
    assertThat(PairingCodeInput.clean("")).isEmpty()
  }

  @Test
  fun aNumberThatNoCodeHasIsTheLetterItLooksLike() {
    assertThat(PairingCodeInput.clean("0189")).isEqualTo("OIB")
    assertThat(PairingCodeInput.clean("234567")).isEqualTo("234567")
  }

  @Test
  fun theDashesAreShownAndTheCursorSkipsThem() {
    val expected = mapOf("" to "", "ABCD" to "ABCD", "ABCDE" to "ABCD-E", "ABCDEFGHIJKLMNOP" to "ABCD-EFGH-IJKL-MNOP")
    expected.forEach { (typed, shown) ->
      val transformed = PairingCodeInput.dashes.filter(AnnotatedString(typed))
      assertThat(transformed.text.text).isEqualTo(shown)
      val offsets = transformed.offsetMapping
      assertThat(offsets.originalToTransformed(typed.length)).isEqualTo(shown.length)
      (0..typed.length).forEach { assertThat(offsets.transformedToOriginal(offsets.originalToTransformed(it))).isEqualTo(it) }
      // Wherever a finger puts the cursor, it is a place of the text.
      (0..shown.length).forEach { assertThat(offsets.transformedToOriginal(it)).isIn(0..typed.length) }
    }
  }

  @Test
  fun everyFailureSaysWhatHappenedAndADeadCodeHowToGetAnother() {
    val newCode = "Press \u201cConnect a phone\u201d on your computer for a new code."
    PairingFailure.entries.forEach { reason ->
      val alive = ConnectCopy.failure(ConnectStage.Failed(reason, sameCodeMayServe = true), resources)
      val dead = ConnectCopy.failure(ConnectStage.Failed(reason, sameCodeMayServe = false), resources)
      assertWithMessage("$reason").that(alive.title).isNotEmpty()
      assertWithMessage("$reason").that(alive.body).isNotEmpty()
      assertWithMessage("$reason").that(alive.body).doesNotContain(newCode)
      assertWithMessage("$reason").that(dead.body).isEqualTo("${alive.body} $newCode")
    }
  }

  @Test
  fun aNoToTheDigitsSaysWhatItMayMean() {
    val words = ConnectCopy.failure(ConnectStage.Failed(PairingFailure.DIGITS_DIFFER, sameCodeMayServe = false), resources)
    assertThat(words.title).isEqualTo("Nothing was connected")
    assertThat(words.body).contains("somebody else may have seen your code")
    assertThat(words.body).contains("for a new code")
  }
}
