package com.mapineda48.phonotrainer.feature.connect

import android.content.ClipData
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.Clipboard
import androidx.hilt.lifecycle.viewmodel.compose.hiltViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.mapineda48.phonotrainer.core.navigation.ConnectKey
import com.mapineda48.phonotrainer.core.navigation.Navigator
import com.mapineda48.phonotrainer.core.navigation.Tab
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Where Connect goes when it ends; pure, so its test covers every way out. */
internal object ConnectExits {
  /** "Go to Home" after pairing (F-02 behaviour 6): Connect leaves the stack and Home shows at its root. */
  fun home(navigator: Navigator) {
    navigator.back()
    navigator.switchTab(Tab.HOME)
  }
}

/** Connect's entry (P-06): the ViewModel for [key]'s mode, each control wired to a call, a destination or the system. */
@Composable
internal fun ConnectRoute(
  key: ConnectKey,
  navigator: Navigator,
  viewModel: ConnectViewModel = hiltViewModel<ConnectViewModel, ConnectViewModel.Factory>(creationCallback = { it.create(key) }),
) {
  val state by viewModel.state.collectAsStateWithLifecycle()
  val actions = remember(viewModel, navigator) {
    ConnectActions(
      onBack = navigator::back,
      onCodeChange = viewModel::setCode,
      onNameChange = viewModel::setPhoneName,
      onConnect = viewModel::connect,
      onAnswer = viewModel::answer,
      onToCode = viewModel::toCode,
      onNotNow = navigator::back,
      onGoHome = { ConnectExits.home(navigator) },
    )
  }
  ConnectScreen(state, actions)
}

/** Puts [text] on the clipboard (the diagnostics, which carry no address, id or key). */
internal fun copyText(scope: CoroutineScope, clipboard: Clipboard, text: String) {
  scope.launch {
    runCatching { clipboard.setClipEntry(ClipEntry(ClipData.newPlainText(CLIP_LABEL, text))) }
  }
}

private const val CLIP_LABEL = "PhonoTrainer"
