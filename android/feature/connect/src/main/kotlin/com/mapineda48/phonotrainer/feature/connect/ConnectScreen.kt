package com.mapineda48.phonotrainer.feature.connect

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.mapineda48.phonotrainer.core.designsystem.component.IconWell
import com.mapineda48.phonotrainer.core.designsystem.component.Kicker
import com.mapineda48.phonotrainer.core.designsystem.component.Notice
import com.mapineda48.phonotrainer.core.designsystem.component.PaperCard
import com.mapineda48.phonotrainer.core.designsystem.component.PhonoText
import com.mapineda48.phonotrainer.core.designsystem.component.PhonoTextField
import com.mapineda48.phonotrainer.core.designsystem.icons.PhonoIcons
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoSpacing
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoTheme
import com.mapineda48.phonotrainer.core.designsystem.theme.tabular
import com.mapineda48.phonotrainer.core.domain.model.LinkWay
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import com.mapineda48.phonotrainer.core.navigation.ConnectMode
import com.mapineda48.phonotrainer.core.ui.PhonoButton
import com.mapineda48.phonotrainer.core.ui.PhonoButtonKind

/** What Connect's controls ask for. */
internal class ConnectActions(
  val onBack: () -> Unit = {},
  val onCodeChange: (String) -> Unit = {},
  val onNameChange: (String) -> Unit = {},
  val onConnect: () -> Unit = {},
  /** "Yes, it's the same" and "No". */
  val onAnswer: (Boolean) -> Unit = {},
  /** "Cancel" while it goes on, and "Type the new code" when it failed. */
  val onToCode: () -> Unit = {},
  /** First run: "Not now" (F-01 behaviour 2). */
  val onNotNow: () -> Unit = {},
  /** Success: "Go to Home" (F-02 behaviour 6). */
  val onGoHome: () -> Unit = {},
)

/**
 * Connect to your computer (docs/phone-link.md 4.2, design 10.2 P-06). First what to do on the computer (the "Phone"
 * page, "Connect a phone") with the field for the code it shows; then each step of the pairing on a page of its own: the
 * wait for the computer to call, with what to check; the six digits next to "Does your computer show the same number?";
 * and how it ended, with what to do. Back returns to the code before it leaves the page.
 */
@Composable
internal fun ConnectScreen(state: ConnectUiState, actions: ConnectActions, modifier: Modifier = Modifier) {
  val atTheCode = state.stage == ConnectStage.Code || state.stage is ConnectStage.Connected
  BackHandler(enabled = !atTheCode, onBack = actions.onToCode)
  // Each step begins at its top, whatever was scrolled before.
  key(state.stage::class) {
    ConnectPage(
      title = stringResource(R.string.connect_title),
      onBack = if (atTheCode) actions.onBack else actions.onToCode,
      listTag = ConnectTags.PAGE,
      modifier = modifier,
    ) {
      when (val stage = state.stage) {
        ConnectStage.Code -> codeItems(state, actions)
        ConnectStage.Listening -> item(key = "listening") { Listening(actions) }
        ConnectStage.Checking -> item(key = "checking") { Checking(actions) }
        is ConnectStage.Comparing -> item(key = "comparing") { Comparing(stage, actions) }
        is ConnectStage.Connected -> item(key = "connected") { Connected(stage, actions) }
        is ConnectStage.Failed -> item(key = "failed") { Failed(stage, actions) }
      }
    }
  }
}

// --- the code --------------------------------------------------------------------------------------------------------

private fun LazyListScope.codeItems(state: ConnectUiState, actions: ConnectActions) {
  item(key = "lede") {
    Lede(stringResource(if (state.mode == ConnectMode.CONNECT_AGAIN) R.string.connect_again_lede else R.string.connect_lede))
  }
  state.pairedName?.let { name ->
    item(key = "paired") {
      Notice(
        body = if (state.outdated) stringResource(R.string.connect_outdated) else stringResource(R.string.connect_replaces, name),
        modifier = Modifier.testTag(ConnectTags.PAIRED),
      )
    }
  }
  item(key = "steps") { StepsCard() }
  item(key = "code") { CodeSection(state, actions) }
  if (state.mode == ConnectMode.FIRST_RUN) item(key = "notNow") { NotNow(actions.onNotNow) }
}

/** What to do on the computer: three numbered steps. */
@Composable
private fun StepsCard() {
  val steps = listOf(R.string.connect_step_1, R.string.connect_step_2, R.string.connect_step_3)
  PaperCard(modifier = Modifier.fillMaxWidth().testTag(ConnectTags.STEPS)) {
    Kicker(stringResource(R.string.connect_steps_title), icon = PhonoIcons.SiteComputer)
    NumberedList(steps.map { AnnotatedString(stringResource(it)) })
  }
}

@Composable
private fun CodeSection(state: ConnectUiState, actions: ConnectActions) {
  Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s12)) {
    GroupTitle(stringResource(R.string.connect_code_title))
    PhonoTextField(
      value = state.code,
      onValueChange = actions.onCodeChange,
      label = stringResource(R.string.connect_code_label),
      placeholder = CODE_PLACEHOLDER,
      keyboardOptions = CODE_KEYBOARD,
      keyboardActions = KeyboardActions(onDone = { actions.onConnect() }),
      visualTransformation = PairingCodeInput.dashes,
      // Security review L-8: no autofill service sees the code.
      secret = true,
      modifier = Modifier.testTag(ConnectTags.CODE),
    )
    PhonoText(
      stringResource(R.string.connect_code_hint),
      style = MaterialTheme.typography.bodyMedium,
      color = PhonoTheme.colors.ink2,
    )
    GroupTitle(stringResource(R.string.connect_name_label), Modifier.padding(top = PhonoSpacing.s8))
    PhonoTextField(
      value = state.phoneName,
      onValueChange = actions.onNameChange,
      label = stringResource(R.string.connect_name_label),
      keyboardOptions = NAME_KEYBOARD,
      modifier = Modifier.testTag(ConnectTags.DEVICE_NAME),
    )
    PhonoText(
      stringResource(R.string.connect_name_hint),
      style = MaterialTheme.typography.bodyMedium,
      color = PhonoTheme.colors.ink2,
    )
    PhonoButton(
      text = stringResource(R.string.connect_connect),
      onClick = actions.onConnect,
      enabled = state.canConnect,
      large = true,
      fillWidth = true,
      leadingIcon = PhonoIcons.Pairing,
      modifier = Modifier.padding(top = PhonoSpacing.s4).testTag(ConnectTags.CONNECT),
    )
  }
}

/** First run (F-01 behaviour 2): "Not now" and "You can connect later from Home." */
@Composable
private fun NotNow(onNotNow: () -> Unit) {
  Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s8)) {
    Hairline()
    PhonoButton(
      text = stringResource(R.string.connect_not_now),
      onClick = onNotNow,
      kind = PhonoButtonKind.QUIET,
      modifier = Modifier.testTag(ConnectTags.NOT_NOW),
    )
    PhonoText(
      stringResource(R.string.connect_not_now_body),
      style = MaterialTheme.typography.bodyMedium,
      color = PhonoTheme.colors.ink2,
    )
  }
}

// --- while it goes on ------------------------------------------------------------------------------------------------

/**
 * Nothing says why a computer does not call, and a code typed wrong is silence too: the phone does not hear the computer
 * that shows another. So what to check is on screen from the beginning.
 */
@Composable
private fun Listening(actions: ConnectActions) = Step(ConnectTags.LISTENING) {
  StepTitle(stringResource(R.string.connect_listening_title))
  PhonoText(
    stringResource(R.string.connect_listening_body),
    style = MaterialTheme.typography.bodyLarge,
    color = PhonoTheme.colors.ink2,
  )
  Checklist()
  Cancel(actions)
}

@Composable
private fun Checklist() {
  val checks = listOf(
    R.string.connect_check_open, R.string.connect_check_code, R.string.connect_check_reach, R.string.connect_check_vpn,
  )
  PaperCard(modifier = Modifier.fillMaxWidth().testTag(ConnectTags.CHECKLIST)) {
    NumberedList(checks.map { AnnotatedString(stringResource(it)) })
  }
}

@Composable
private fun Checking(actions: ConnectActions) = Step(ConnectTags.CHECKING) {
  StepTitle(stringResource(R.string.connect_checking_title))
  PhonoText(
    stringResource(R.string.connect_checking_body),
    style = MaterialTheme.typography.bodyLarge,
    color = PhonoTheme.colors.ink2,
  )
  Cancel(actions)
}

@Composable
private fun Comparing(stage: ConnectStage.Comparing, actions: ConnectActions) = Step(ConnectTags.COMPARING) {
  val asking = stage.asksHere && !stage.saidYes
  StepTitle(stringResource(R.string.connect_digits_title))
  PaperCard(modifier = Modifier.fillMaxWidth()) {
    val spoken = stage.digits.toList().joinToString(" ")
    PhonoText(
      stage.digits.chunked(DIGITS_GROUP).joinToString(" "),
      style = MaterialTheme.typography.displayMedium.tabular(),
      color = PhonoTheme.colors.ink,
      modifier = Modifier.testTag(ConnectTags.DIGITS).semantics { contentDescription = spoken },
    )
  }
  PhonoText(
    stringResource(
      when {
        asking -> R.string.connect_digits_ask
        stage.asksHere -> R.string.connect_digits_said_yes
        else -> R.string.connect_digits_there
      },
    ),
    style = MaterialTheme.typography.bodyLarge,
    color = PhonoTheme.colors.ink,
    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
  )
  if (stage.over == LinkWay.USB) {
    Notice(body = stringResource(R.string.connect_digits_usb), modifier = Modifier.testTag(ConnectTags.OVER_USB))
  }
  if (asking) {
    PhonoButton(
      text = stringResource(R.string.connect_digits_yes),
      onClick = { actions.onAnswer(true) },
      large = true,
      fillWidth = true,
      modifier = Modifier.testTag(ConnectTags.SAME),
    )
    PhonoButton(
      text = stringResource(R.string.connect_digits_no),
      onClick = { actions.onAnswer(false) },
      kind = PhonoButtonKind.SECONDARY,
      large = true,
      fillWidth = true,
      modifier = Modifier.testTag(ConnectTags.DIFFERENT),
    )
  } else {
    Cancel(actions)
  }
}

@Composable
private fun Cancel(actions: ConnectActions) {
  PhonoButton(
    text = stringResource(R.string.connect_cancel),
    onClick = actions.onToCode,
    kind = PhonoButtonKind.SECONDARY,
    fillWidth = true,
    modifier = Modifier.testTag(ConnectTags.CANCEL),
  )
}

// --- how it ended ----------------------------------------------------------------------------------------------------

@Composable
private fun Connected(stage: ConnectStage.Connected, actions: ConnectActions) = Step(ConnectTags.SUCCESS) {
  IconWell(icon = PhonoIcons.ConnConnected, filled = true, size = WELL)
  StepTitle(stringResource(R.string.connect_success_title, stage.name))
  PhonoText(
    stringResource(R.string.connect_success_body),
    style = MaterialTheme.typography.bodyLarge,
    color = PhonoTheme.colors.ink,
  )
  PhonoButton(
    text = stringResource(R.string.connect_success_home),
    onClick = actions.onGoHome,
    large = true,
    fillWidth = true,
    trailingIcon = PhonoIcons.ArrowRight,
    modifier = Modifier.testTag(ConnectTags.SUCCESS_ACTION),
  )
}

@Composable
private fun Failed(stage: ConnectStage.Failed, actions: ConnectActions) = Step(ConnectTags.FAILED) {
  val resources = LocalResources.current
  val words = remember(stage, resources) { ConnectCopy.failure(stage, resources) }
  IconWell(icon = PhonoIcons.StatusAttention, size = WELL)
  StepTitle(words.title)
  PhonoText(words.body, style = MaterialTheme.typography.bodyLarge, color = PhonoTheme.colors.ink)
  if (stage.reason == PairingFailure.NOTHING_CALLED) Checklist()
  if (stage.sameCodeMayServe) {
    PhonoButton(
      text = stringResource(R.string.connect_try_again),
      onClick = actions.onConnect,
      large = true,
      fillWidth = true,
      modifier = Modifier.testTag(ConnectTags.TRY_AGAIN),
    )
  }
  PhonoButton(
    text = stringResource(if (stage.sameCodeMayServe) R.string.connect_change_code else R.string.connect_new_code),
    onClick = actions.onToCode,
    kind = if (stage.sameCodeMayServe) PhonoButtonKind.SECONDARY else PhonoButtonKind.PRIMARY,
    large = true,
    fillWidth = true,
    modifier = Modifier.testTag(ConnectTags.NEW_CODE),
  )
}

@Composable
private fun Step(tag: String, content: @Composable () -> Unit) {
  Column(
    modifier = Modifier.fillMaxWidth().padding(top = PhonoSpacing.s16).testTag(tag),
    verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s16),
  ) { content() }
}

/** What is happening now: a heading, and what TalkBack says when it changes. */
@Composable
private fun StepTitle(text: String) {
  PhonoText(
    text,
    style = MaterialTheme.typography.displaySmall,
    color = PhonoTheme.colors.ink,
    modifier = Modifier.semantics {
      heading()
      liveRegion = LiveRegionMode.Polite
    },
  )
}

/** The code's keyboard (security review L-8): letters and numbers, kept out of the keyboard's history. */
internal val CODE_KEYBOARD = KeyboardOptions(
  keyboardType = KeyboardType.Password,
  autoCorrectEnabled = false,
  imeAction = ImeAction.Done,
)

private val NAME_KEYBOARD = KeyboardOptions(capitalization = KeyboardCapitalization.Words, imeAction = ImeAction.Done)

private const val CODE_PLACEHOLDER = "ABCD-EFGH-IJKL-MNOP"
private const val DIGITS_GROUP = 3
private val WELL = 64.dp
