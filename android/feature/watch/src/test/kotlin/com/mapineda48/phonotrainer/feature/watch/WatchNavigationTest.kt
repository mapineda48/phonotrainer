package com.mapineda48.phonotrainer.feature.watch

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.viewModelScope
import androidx.navigation3.runtime.NavKey
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.navigation.FeedStart
import com.mapineda48.phonotrainer.core.navigation.NavTarget
import com.mapineda48.phonotrainer.core.navigation.Navigator
import com.mapineda48.phonotrainer.core.navigation.Tab
import com.mapineda48.phonotrainer.core.navigation.WatchKey
import com.mapineda48.phonotrainer.core.testing.TestClock
import com.mapineda48.phonotrainer.core.testing.fake.app.FakeCoachMarkRepository
import com.mapineda48.phonotrainer.core.testing.fake.app.FakeSettingsRepository
import com.mapineda48.phonotrainer.core.testing.fake.app.FakeUserMessages
import com.mapineda48.phonotrainer.core.testing.fake.connectivity.FakeComputerStatusRepository
import com.mapineda48.phonotrainer.core.testing.fake.content.FakeDidacticContent
import com.mapineda48.phonotrainer.core.testing.fake.content.FakeReferenceRepository
import com.mapineda48.phonotrainer.core.testing.fake.corpus.FakeClipContentRepository
import com.mapineda48.phonotrainer.core.testing.fake.corpus.FakeOccurrenceRepository
import com.mapineda48.phonotrainer.core.testing.fake.corpus.FakeShortRepository
import com.mapineda48.phonotrainer.core.testing.fake.player.FakeFeedPlayer
import com.mapineda48.phonotrainer.core.testing.fake.player.FakeShadowingRunner
import com.mapineda48.phonotrainer.core.testing.fake.player.FakeSpanPlayer
import com.mapineda48.phonotrainer.core.testing.fake.study.FakeProgressRepository
import com.mapineda48.phonotrainer.core.testing.fake.study.FakeSavedRepository
import com.mapineda48.phonotrainer.core.testing.fake.study.FakeSetRepository
import com.mapineda48.phonotrainer.core.testing.fake.sync.FakeClipRepository
import com.mapineda48.phonotrainer.core.testing.fake.sync.FakeSyncController
import com.mapineda48.phonotrainer.core.ui.extension.PhraseDetailsEntry
import com.mapineda48.phonotrainer.core.ui.extension.RecordSection
import java.util.Optional
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/** The Watch route's wiring that composes (`WatchNavigation.kt`). */
@RunWith(RobolectricTestRunner::class)
class WatchNavigationTest {
  @get:Rule
  val compose = createComposeRule()

  private val viewModel = WatchViewModel(
    key = WatchKey(FeedStart.TodaySet),
    savedState = SavedStateHandle(),
    player = FakeFeedPlayer(),
    spanPlayer = FakeSpanPlayer(),
    shadowing = FakeShadowingRunner(),
    shorts = FakeShortRepository(),
    content = FakeClipContentRepository(),
    occurrences = FakeOccurrenceRepository(),
    clips = FakeClipRepository(),
    messages = FakeUserMessages(),
    sets = FakeSetRepository(),
    progress = FakeProgressRepository(),
    saved = FakeSavedRepository(),
    settingsRepository = FakeSettingsRepository(),
    coachMarks = FakeCoachMarkRepository(),
    reference = FakeReferenceRepository(),
    didactic = FakeDidacticContent(),
    computer = FakeComputerStatusRepository(),
    sync = FakeSyncController(),
    clock = TestClock(),
    cpu = Dispatchers.Unconfined,
    phraseDetails = Optional.empty<PhraseDetailsEntry>(),
    recordSection = Optional.empty<RecordSection>(),
  )

  @After
  fun tearDown() {
    viewModel.viewModelScope.cancel()
  }

  /**
   * The end cards' callbacks are built once per feed (round-1 review of `endCallbacks`): recomposing the route keeps
   * the same value, so `WatchActions` stays equal and the screen can skip.
   */
  @Test
  fun theEndCallbacksStayTheSameAcrossRecompositions() {
    var tick by mutableIntStateOf(0)
    val ticks = mutableListOf<Int>()
    val built = mutableListOf<EndCallbacks>()
    compose.setContent {
      // Reading the tick recomposes this content at each change, as a new feed state recomposes the route.
      ticks += tick
      built += rememberEndCallbacks(viewModel, NoNavigator)
    }
    repeat(RECOMPOSITIONS) {
      tick++
      compose.waitForIdle()
    }

    assertThat(ticks).containsExactly(0, 1, 2).inOrder()
    assertThat(built.distinct()).hasSize(1)
  }

  /**
   * The route tells the feed whether Watch stops only because the activity is recreated for a configuration change, at
   * the stop and at the disposal that follows, so the feed keeps its clip through a rotation (QT-10, spec 5.2); a real
   * stop, and a real disposal, say it is not.
   */
  @Test
  fun aStopAndADisposalSayWhetherTheActivityIsOnlyRecreated() {
    val owner = Owner()
    var recreating = false
    val told = mutableListOf<Pair<Boolean, Boolean>>()
    val stop = observeVisibility(owner.lifecycle, { recreating }) { visible, changing -> told += visible to changing }

    owner.lifecycle.currentState = Lifecycle.State.RESUMED
    owner.lifecycle.currentState = Lifecycle.State.CREATED
    owner.lifecycle.currentState = Lifecycle.State.STARTED
    recreating = true
    owner.lifecycle.currentState = Lifecycle.State.CREATED
    stop()
    owner.lifecycle.currentState = Lifecycle.State.STARTED

    assertThat(told).containsExactly(true to false, false to false, true to false, false to true, false to true).inOrder()

    // A route that leaves the composition for good (Back to Home, another tab).
    told.clear()
    recreating = false
    observeVisibility(owner.lifecycle, { recreating }) { visible, changing -> told += visible to changing }()
    assertThat(told).containsExactly(true to false, false to false).inOrder()
  }

  private class Owner : LifecycleOwner {
    override val lifecycle = LifecycleRegistry(this).apply { currentState = Lifecycle.State.CREATED }
  }

  private object NoNavigator : Navigator {
    override fun navigate(key: NavKey) = Unit

    override fun back() = Unit

    override fun switchTab(tab: Tab) = Unit

    override fun open(target: NavTarget) = Unit
  }

  private companion object {
    const val RECOMPOSITIONS = 2
  }
}
