package com.mapineda48.phonotrainer.feature.connect

import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import com.mapineda48.phonotrainer.core.domain.api.ComputerStatusRepository
import com.mapineda48.phonotrainer.core.domain.api.PairingRepository
import com.mapineda48.phonotrainer.core.domain.model.PairedComputer
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import com.mapineda48.phonotrainer.core.domain.model.PairingStep
import com.mapineda48.phonotrainer.core.navigation.ConnectKey
import dagger.assisted.Assisted
import dagger.assisted.AssistedFactory
import dagger.assisted.AssistedInject
import dagger.hilt.android.lifecycle.HiltViewModel
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * Connect to your computer (docs/phone-link.md 4.2, design 10.2 P-06), over `PairingRepository`: the code goes in, each
 * step comes out, and leaving at any moment leaves nothing behind, because the pairing lives as long as the collection
 * of its steps. The phone's name survives process death; the code does not, being a secret that lasts two minutes.
 */
@HiltViewModel(assistedFactory = ConnectViewModel.Factory::class)
internal class ConnectViewModel @AssistedInject constructor(
  @Assisted key: ConnectKey,
  private val pairing: PairingRepository,
  computer: ComputerStatusRepository,
  phoneModel: PhoneModel,
  private val savedState: SavedStateHandle,
) : ViewModel() {
  private val local = MutableStateFlow(
    ConnectUiState(
      mode = key.mode,
      phoneName = savedState[PHONE_NAME] ?: phoneModel.name().take(ConnectUiState.NAME_MAX),
    ),
  )
  private var pairingJob: Job? = null

  val state: StateFlow<ConnectUiState> = combine(local, computer.paired, ::with)
    .stateIn(viewModelScope, SharingStarted.WhileSubscribed(STOP_TIMEOUT_MS), with(local.value, computer.paired.value))

  fun setCode(text: String) = local.update { it.copy(code = PairingCodeInput.clean(text)) }

  fun setPhoneName(text: String) {
    val name = text.take(ConnectUiState.NAME_MAX)
    savedState[PHONE_NAME] = name
    local.update { it.copy(phoneName = name) }
  }

  /** "Connect", and "Try again" with the code that is still typed. */
  fun connect() {
    val now = local.value
    val stage = now.stage
    if (!now.canConnect && !(stage is ConnectStage.Failed && stage.sameCodeMayServe)) return
    pairingJob?.cancel()
    local.update { it.copy(stage = ConnectStage.Listening) }
    pairingJob = viewModelScope.launch {
      pairing.pair(now.code, now.phoneName).collect { step -> local.update { it.after(step) } }
    }
  }

  /** The answer to "Does your computer show the same number?". */
  fun answer(same: Boolean) {
    val asking = local.value.stage as? ConnectStage.Comparing ?: return
    if (!asking.asksHere || asking.saidYes) return
    if (same) local.update { it.copy(stage = asking.copy(saidYes = true)) }
    pairing.answerDigits(asking.digits, same)
  }

  /** "Cancel", Back or "Type the new code": to the code, with whatever was going on ended. */
  fun toCode() {
    pairingJob?.cancel()
    pairingJob = null
    local.update {
      val spent = (it.stage as? ConnectStage.Failed)?.sameCodeMayServe == false || it.stage is ConnectStage.Comparing
      it.copy(stage = ConnectStage.Code, code = if (spent) "" else it.code)
    }
  }

  private fun ConnectUiState.after(step: PairingStep): ConnectUiState = when (step) {
    PairingStep.Listening -> copy(stage = ConnectStage.Listening)
    PairingStep.Checking -> copy(stage = ConnectStage.Checking)
    is PairingStep.Comparing -> copy(stage = ConnectStage.Comparing(step.digits, step.over, step.asksHere))
    is PairingStep.Paired -> copy(stage = ConnectStage.Connected(step.computer.name), code = "")
    is PairingStep.Failed -> copy(stage = ConnectStage.Failed(step.reason, step.sameCodeMayServe))
  }

  /** The computer it replaces is not named once the new one took its place. */
  private fun with(local: ConnectUiState, paired: PairedComputer?): ConnectUiState =
    if (local.stage is ConnectStage.Connected) {
      local
    } else {
      local.copy(pairedName = paired?.name, outdated = paired?.outdated == true)
    }

  @AssistedFactory
  interface Factory {
    fun create(key: ConnectKey): ConnectViewModel
  }

  private companion object {
    const val STOP_TIMEOUT_MS = 5_000L
    const val PHONE_NAME = "phoneName"
  }
}
