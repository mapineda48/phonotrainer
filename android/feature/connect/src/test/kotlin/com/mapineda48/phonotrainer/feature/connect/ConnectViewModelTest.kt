package com.mapineda48.phonotrainer.feature.connect

import androidx.lifecycle.SavedStateHandle
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.LinkWay
import com.mapineda48.phonotrainer.core.domain.model.PairedComputer
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import com.mapineda48.phonotrainer.core.domain.model.PairingStep
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.navigation.ConnectKey
import com.mapineda48.phonotrainer.core.navigation.ConnectMode
import com.mapineda48.phonotrainer.core.testing.MainDispatcherRule
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeComputerStatusRepository
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakePairingRepository
import java.time.Instant
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Rule
import org.junit.Test

/**
 * Connect's ViewModel on the settable fakes: each step of the pairing on its page, the question for a typed code asked
 * once, a code that served never offered again, and leaving at any moment ending the pairing.
 */
@OptIn(ExperimentalCoroutinesApi::class)
class ConnectViewModelTest {
  @get:Rule
  val main = MainDispatcherRule()

  private val pairing = FakePairingRepository()
  private val computer = FakeComputerStatusRepository()
  private val code = ConnectSamples.CODE

  private fun TestScope.viewModel(mode: ConnectMode = ConnectMode.FROM_HOME, saved: SavedStateHandle = SavedStateHandle()) =
    ConnectViewModel(ConnectKey(mode), pairing, computer, { "Galaxy phone" }, saved).also { viewModel ->
      backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) { viewModel.state.collect {} }
    }

  private fun paired(name: String = "Study desk", outdated: Boolean = false) = PairedComputer(
    serverId = ServerId("a1b2c3d4e5f6a7b8"),
    name = name,
    deviceId = DeviceId("d1"),
    deviceName = "Galaxy phone",
    libraryId = LibraryId("l1"),
    pairedAt = Instant.parse("2026-10-18T09:00:00Z"),
    lastSeen = null,
    lastSync = null,
    apiVersion = null,
    capabilities = null,
    outdated = outdated,
  )

  private val ConnectViewModel.stage get() = state.value.stage

  @Test
  fun onlyAWholeCodeIsSentWithThePhonesName() = runTest {
    val viewModel = viewModel()
    viewModel.setCode("abcd-efgh-ijkl-mno")
    assertThat(viewModel.state.value.canConnect).isFalse()
    viewModel.connect()
    assertThat(pairing.pairings).isEmpty()

    viewModel.setCode("abcd-efgh-ijkl-mnop")
    viewModel.setPhoneName("Kitchen phone")
    assertThat(viewModel.state.value.canConnect).isTrue()
    viewModel.connect()
    viewModel.connect()
    assertThat(pairing.pairings).containsExactly(FakePairingRepository.Pairing(code, "Kitchen phone"))
    assertThat(viewModel.stage).isEqualTo(ConnectStage.Listening)
  }

  @Test
  fun aTypedCodeIsAskedAboutOnceAndConnectedWithTheComputersYes() = runTest {
    val viewModel = viewModel()
    viewModel.setCode(code)
    viewModel.connect()
    pairing.say(PairingStep.Checking)
    assertThat(viewModel.stage).isEqualTo(ConnectStage.Checking)

    pairing.say(PairingStep.Comparing("482913", LinkWay.WIFI, asksHere = true))
    assertThat(viewModel.stage).isEqualTo(ConnectStage.Comparing("482913", LinkWay.WIFI, asksHere = true))
    viewModel.answer(true)
    viewModel.answer(true)
    viewModel.answer(false)
    assertThat(pairing.answers).containsExactly("482913" to true)
    assertThat(viewModel.stage).isEqualTo(ConnectStage.Comparing("482913", LinkWay.WIFI, asksHere = true, saidYes = true))

    computer.pairedState.value = paired()
    pairing.say(PairingStep.Paired(paired()))
    assertThat(viewModel.stage).isEqualTo(ConnectStage.Connected("Study desk"))
    assertThat(viewModel.state.value.code).isEmpty()
    assertThat(viewModel.state.value.pairedName).isNull()
  }

  @Test
  fun aNoEndsItAndTheCodeIsNotOfferedAgain() = runTest {
    val viewModel = viewModel()
    viewModel.setCode(code)
    viewModel.connect()
    pairing.say(PairingStep.Comparing("482913", LinkWay.WIFI, asksHere = true))
    viewModel.answer(false)
    assertThat(pairing.answers).containsExactly("482913" to false)

    pairing.say(PairingStep.Failed(PairingFailure.DIGITS_DIFFER, sameCodeMayServe = false))
    assertThat(viewModel.stage).isEqualTo(ConnectStage.Failed(PairingFailure.DIGITS_DIFFER, sameCodeMayServe = false))
    viewModel.connect()
    assertThat(pairing.pairings).hasSize(1)
    viewModel.toCode()
    assertThat(viewModel.stage).isEqualTo(ConnectStage.Code)
    assertThat(viewModel.state.value.code).isEmpty()
  }

  @Test
  fun aScannedCodeIsNotAskedAboutHere() = runTest {
    val viewModel = viewModel()
    viewModel.setCode(code)
    viewModel.connect()
    pairing.say(PairingStep.Comparing("482913", LinkWay.USB, asksHere = false))
    viewModel.answer(true)
    assertThat(pairing.answers).isEmpty()
  }

  @Test
  fun whenNothingCalledTheSameCodeCanBeTriedAgain() = runTest {
    pairing.steps = listOf(PairingStep.Listening, PairingStep.Failed(PairingFailure.NOTHING_CALLED, sameCodeMayServe = true))
    val viewModel = viewModel()
    viewModel.setCode(code)
    viewModel.connect()
    assertThat(viewModel.stage).isEqualTo(ConnectStage.Failed(PairingFailure.NOTHING_CALLED, sameCodeMayServe = true))
    viewModel.connect()
    assertThat(pairing.pairings).hasSize(2)
    viewModel.toCode()
    assertThat(viewModel.state.value.code).isEqualTo(code)
  }

  @Test
  fun cancellingEndsThePairing() = runTest {
    val viewModel = viewModel()
    viewModel.setCode(code)
    viewModel.connect()
    assertThat(pairing.ended).isEqualTo(0)
    viewModel.toCode()
    assertThat(pairing.ended).isEqualTo(1)
    assertThat(viewModel.stage).isEqualTo(ConnectStage.Code)
    assertThat(viewModel.state.value.code).isEqualTo(code)
  }

  /** The digits were shown: the code went to the computer, and serves no more. */
  @Test
  fun cancellingAtTheDigitsForgetsTheCode() = runTest {
    val viewModel = viewModel()
    viewModel.setCode(code)
    viewModel.connect()
    pairing.say(PairingStep.Comparing("482913", LinkWay.WIFI, asksHere = true))
    viewModel.toCode()
    assertThat(pairing.ended).isEqualTo(1)
    assertThat(viewModel.state.value.code).isEmpty()
  }

  @Test
  fun theComputerItReplacesIsNamedAndAnOldPairingExplained() = runTest {
    computer.pairedState.value = paired(outdated = true)
    val viewModel = viewModel()
    assertThat(viewModel.state.value.pairedName).isEqualTo("Study desk")
    assertThat(viewModel.state.value.outdated).isTrue()
    computer.pairedState.value = paired()
    assertThat(viewModel.state.value.outdated).isFalse()
  }

  @Test
  fun theNameSurvivesProcessDeathAndTheCodeDoesNot() = runTest {
    val saved = SavedStateHandle()
    val first = viewModel(saved = saved)
    first.setPhoneName("x".repeat(80))
    first.setCode(code)
    assertThat(saved.keys().mapNotNull { saved.get<Any>(it) }).doesNotContain(code)

    val again = viewModel(saved = saved)
    assertThat(again.state.value.phoneName).isEqualTo("x".repeat(ConnectUiState.NAME_MAX))
    assertThat(again.state.value.code).isEmpty()
  }
}
