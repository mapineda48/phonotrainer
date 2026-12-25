package com.mapineda48.phonotrainer.feature.connect

import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.autofill.ContentDataType
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.text.input.KeyboardType
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import com.mapineda48.phonotrainer.core.testing.screen.PhonoScreenRule
import com.mapineda48.phonotrainer.core.testing.screen.ScreenVariant
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Connect to your computer (docs/phone-link.md 4.2, design 10.2 P-06): the words of each step, what can be pressed at
 * each, the question that only a typed code asks here, the code's keyboard (L-8), and the accessibility audit at font
 * scale 2.0, light and dark, on every step and every failure.
 */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = TALL_WINDOW)
class ConnectScreenTest {
  @get:Rule
  val screen = PhonoScreenRule()

  private val compose get() = screen.compose
  private val calls = mutableListOf<String>()
  private val actions = ConnectActions(
    onBack = { calls += "back" },
    onCodeChange = { calls += "code:$it" },
    onNameChange = { calls += "name:$it" },
    onConnect = { calls += "connect" },
    onAnswer = { calls += "answer:$it" },
    onToCode = { calls += "toCode" },
    onNotNow = { calls += "notNow" },
    onGoHome = { calls += "home" },
  )

  private fun check(state: ConnectUiState, assertions: () -> Unit) =
    screen.checkEach(ScreenVariant.REQUIRED, { ConnectScreen(state, actions) }) { assertions() }

  private fun has(tag: String): Boolean = compose.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

  /** The field itself, inside the one that has its tag. */
  private fun field(tag: String) = compose.onNode(hasSetTextAction() and hasAnyAncestor(hasTestTag(tag)))

  @Test
  fun theFirstRunSaysWhatToDoOnTheComputerAndOffersNotNow() = check(ConnectSamples.firstRun) {
    val steps = compose.textsOf(ConnectTags.STEPS)
    assertThat(steps).contains("Open PhonoTrainer.")
    assertThat(steps).contains("Open the \u201cPhone\u201d page and press \u201cConnect a phone\u201d.")
    assertThat(steps).contains("Type here the 16 letters and numbers it shows.")
    assertThat(compose.textsOf(ConnectTags.PAGE)).contains("Name of this phone on your computer")
    assertThat(compose.textsOf(ConnectTags.NOT_NOW)).contains("Not now")
    compose.onNodeWithTag(ConnectTags.CONNECT).assertIsNotEnabled()
    assertThat(has(ConnectTags.PAIRED)).isFalse()
  }

  @Test
  fun aWholeCodeCanBeSent() = check(ConnectSamples.typed) {
    assertThat(has(ConnectTags.NOT_NOW)).isFalse()
    compose.onNodeWithTag(ConnectTags.CONNECT).assertIsEnabled()
  }

  @Test
  fun anOldPairingIsExplained() = check(ConnectSamples.outdated) {
    val notice = compose.textsOf(ConnectTags.PAIRED)
    assertThat(notice).contains("this phone has to connect to it again, once")
    assertThat(notice).contains("Your clips stay on this phone")
  }

  @Test
  fun connectAgainNamesTheComputerThatIsReplaced() = check(ConnectSamples.connectAgain) {
    assertThat(compose.textsOf(ConnectTags.PAIRED)).contains("This phone is connected to Study desk.")
    assertThat(compose.textsOf(ConnectTags.PAGE)).contains("your clips and requests stay as they are")
  }

  @Test
  fun whileItWaitsItSaysWhatToCheck() = check(ConnectSamples.listening) {
    val page = compose.textsOf(ConnectTags.LISTENING)
    assertThat(page).contains("Waiting for your computer\u2026")
    assertThat(page).contains("Is the code you typed the one it shows now?")
    assertThat(page).contains("on the same Wi-Fi? Or connect them with the USB cable")
    assertThat(has(ConnectTags.CANCEL)).isTrue()
    assertThat(has(ConnectTags.CODE)).isFalse()
  }

  @Test
  fun checkingCanBeCancelled() = check(ConnectSamples.checking) {
    assertThat(compose.textsOf(ConnectTags.CHECKING)).contains("Checking your computer\u2026")
    assertThat(has(ConnectTags.CANCEL)).isTrue()
  }

  @Test
  fun aTypedCodeIsAskedAboutHere() = check(ConnectSamples.asked) {
    val page = compose.textsOf(ConnectTags.COMPARING)
    assertThat(page).contains("Does your computer show the same number?")
    assertThat(page).contains("482 913")
    // One by one, not "four hundred and eighty-two".
    assertThat(compose.spokenOf(ConnectTags.DIGITS)).contains("4 8 2 9 1 3")
    assertThat(page).contains("If it shows another number, or none, say no")
    assertThat(has(ConnectTags.SAME)).isTrue()
    assertThat(has(ConnectTags.DIFFERENT)).isTrue()
    assertThat(has(ConnectTags.OVER_USB)).isFalse()
  }

  @Test
  fun afterTheYesTheComputerIsTheOneToConfirm() = check(ConnectSamples.saidYes) {
    assertThat(compose.textsOf(ConnectTags.COMPARING)).contains("Now confirm on your computer.")
    assertThat(has(ConnectTags.SAME)).isFalse()
    assertThat(has(ConnectTags.DIFFERENT)).isFalse()
    assertThat(has(ConnectTags.CANCEL)).isTrue()
  }

  @Test
  fun aScannedCodeIsConfirmedOnTheComputerOnlyAndUsbSaysWhatItAllows() = check(ConnectSamples.shownOverUsb) {
    assertThat(has(ConnectTags.SAME)).isFalse()
    assertThat(compose.textsOf(ConnectTags.COMPARING)).contains("confirm on your computer")
    assertThat(compose.textsOf(ConnectTags.OVER_USB)).contains("synchronize with this computer over USB")
  }

  @Test
  fun successSaysConnectedAndOffersHome() = check(ConnectSamples.connected) {
    assertThat(compose.textsOf(ConnectTags.SUCCESS)).contains("Connected to Study desk")
    assertThat(compose.textsOf(ConnectTags.SUCCESS_ACTION)).contains("Go to Home")
    assertThat(has(ConnectTags.STEPS)).isFalse()
  }

  @Test
  fun everyFailureReadsAtEveryVariantAndOffersOnlyWhatCanWork() {
    var state by mutableStateOf(ConnectSamples.failed(PairingFailure.NOTHING_CALLED))
    screen.checkEach(ScreenVariant.REQUIRED, { ConnectScreen(state, actions) }) {
      PairingFailure.entries.forEach { reason ->
        listOf(true, false).forEach { sameCode ->
          state = ConnectSamples.failed(reason, sameCode)
          compose.waitForIdle()
          assertWithMessage("$reason").that(has(ConnectTags.TRY_AGAIN)).isEqualTo(sameCode)
          assertWithMessage("$reason").that(compose.textsOf(ConnectTags.NEW_CODE))
            .contains(if (sameCode) "Change the code" else "Type the new code")
          assertWithMessage("$reason").that(has(ConnectTags.CHECKLIST)).isEqualTo(reason == PairingFailure.NOTHING_CALLED)
          screen.audit()
        }
      }
    }
  }

  @Test
  fun everyControlCallsItsAction() {
    var state by mutableStateOf(ConnectSamples.firstRun)
    screen.setContent { ConnectScreen(state, actions) }
    fun at(next: ConnectUiState, vararg tags: String) {
      state = next
      compose.waitForIdle()
      tags.forEach { compose.onNodeWithTag(it).performClick() }
    }
    at(ConnectSamples.firstRun, ConnectTags.NOT_NOW)
    field(ConnectTags.CODE).performTextReplacement("ABCD")
    field(ConnectTags.DEVICE_NAME).performTextReplacement("Kitchen phone")
    at(ConnectSamples.typed, ConnectTags.CONNECT)
    at(ConnectSamples.listening, ConnectTags.CANCEL)
    at(ConnectSamples.asked, ConnectTags.SAME, ConnectTags.DIFFERENT)
    at(ConnectSamples.failed(PairingFailure.NOTHING_CALLED, sameCodeMayServe = true), ConnectTags.TRY_AGAIN, ConnectTags.NEW_CODE)
    at(ConnectSamples.connected, ConnectTags.SUCCESS_ACTION)
    // A field whose new text the state does not take says its old one again: here the state never does.
    assertThat(calls).containsAtLeast(
      "notNow", "code:ABCD", "name:Kitchen phone", "connect", "toCode", "answer:true", "answer:false", "connect", "toCode", "home",
    ).inOrder()
  }

  @Test
  fun backReturnsToTheCodeBeforeItLeavesThePage() {
    var state by mutableStateOf(ConnectSamples.listening)
    var dispatcher: OnBackPressedDispatcher? = null
    screen.setContent {
      dispatcher = LocalOnBackPressedDispatcherOwner.current?.onBackPressedDispatcher
      ConnectScreen(state, actions)
    }
    listOf(ConnectSamples.listening, ConnectSamples.asked, ConnectSamples.failed(PairingFailure.CODE_USED)).forEach {
      state = it
      compose.waitForIdle()
      compose.runOnIdle { checkNotNull(dispatcher).onBackPressed() }
      compose.waitForIdle()
    }
    assertThat(calls).containsExactly("toCode", "toCode", "toCode")
  }

  @Test
  fun theCodeFieldKeepsTheCodeOutOfTheKeyboardsHistory() {
    // Security review L-8: a password keyboard without autocorrect; and no autofill content type on the field.
    assertThat(CODE_KEYBOARD.keyboardType).isEqualTo(KeyboardType.Password)
    assertThat(CODE_KEYBOARD.autoCorrectEnabled).isFalse()
    screen.setContent { ConnectScreen(ConnectSamples.typed, actions) }
    val code = field(ConnectTags.CODE).fetchSemanticsNode().config
    // Autofill services see only nodes whose data type is not None (Compose's AndroidAutofillManager).
    assertThat(code.getOrNull(SemanticsProperties.ContentDataType)).isEqualTo(ContentDataType.None)
    assertThat(code.getOrNull(SemanticsProperties.EditableText)?.text).isEqualTo("ABCD-EFGH-IJKL-MNOP")
  }
}
