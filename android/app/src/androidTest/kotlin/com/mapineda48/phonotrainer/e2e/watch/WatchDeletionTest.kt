package com.mapineda48.phonotrainer.e2e.watch

import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.core.common.log.PhonoLog
import com.mapineda48.phonotrainer.core.domain.api.ClipRepository
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.domain.api.SyncController
import com.mapineda48.phonotrainer.core.domain.api.UserMessages
import com.mapineda48.phonotrainer.core.domain.model.ClipDetail
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.SyncReason
import com.mapineda48.phonotrainer.core.domain.model.UserMessageKind
import com.mapineda48.phonotrainer.core.navigation.FeedStart
import com.mapineda48.phonotrainer.core.navigation.HomeKey
import com.mapineda48.phonotrainer.core.navigation.WatchKey
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.library.LibraryRobot
import com.mapineda48.phonotrainer.e2e.support.TestSeeder
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import java.util.concurrent.ConcurrentHashMap
import javax.inject.Inject
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/**
 * A clip deleted on the computer while its short plays in the feed (spec 7.9, QT-10), and the activity recreated
 * meanwhile, as a rotation, split screen or a theme or font-scale switch does (spec 5.2: rotation loses no content):
 * on the real stack, the learner never left the feed, so the clip stays, with no notice, through the recreation; it
 * goes, with one notice, once the learner leaves the feed, and the other clip stays.
 */
@HiltAndroidTest
class WatchDeletionTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  @get:Rule(order = 2)
  val guard = HangGuard { if (::log.isInitialized) log else PhonoLog.NONE }

  @Inject lateinit var settings: SettingsRepository

  @Inject lateinit var seeder: TestSeeder

  @Inject lateinit var clips: ClipRepository

  @Inject lateinit var sync: SyncController

  @Inject lateinit var messages: UserMessages

  @Inject lateinit var log: PhonoLog

  private val phono = PhonoRobot(compose)
  private val watch = WatchRobot(compose, phono)
  private val library = LibraryRobot(compose, phono)
  private val recorder = CoroutineScope(SupervisorJob() + Dispatchers.Default)

  /** The messages posted since the test began recording them, by id (each one once). */
  private val posted = ConcurrentHashMap<Long, UserMessageKind>()

  @Before
  fun setUp() {
    hilt.inject()
    runBlocking { settings.update { it.copy(welcomeDone = true) } }
    phono.launch()
  }

  @After
  fun tearDown() {
    recorder.cancel()
    if (phono.isLaunched()) phono.scenario.close()
  }

  @Test
  fun aClipDeletedWhileItPlaysStaysThroughARecreationAndGoesOnceTheLearnerLeaves() {
    val deleted = runBlocking {
      seeder.seedAudioClip(DELETED, FixtureClips.synthetic(words = PHRASES * WORDS_PER_PHRASE, phrases = PHRASES))
    }
    val other = runBlocking { seeder.seedLibrary(OTHER, video = false) }.single()
    watch.openInOrder(deleted)
    watch.waitForPlaying(true)
    watch.tapNext()
    val short = watch.current()
    recordMessages()

    // The computer deletes it while it plays: the feed holds it, so it stays, marked.
    seeder.computer.deleteJob(deleted)
    awaitMarkedDeleted(deleted)

    // A configuration change recreates the activity: Watch stops and comes back, but the learner never left the feed.
    phono.scenario.recreate()
    phono.assertShown(WatchKey(FeedStart.InOrder(deleted, firstSegment = null, fromStart = true)))
    watch.waitForPosition(short)
    assertThat(detail(deleted)?.deletedOnComputer).isTrue()
    assertThat(removalNotices()).isEqualTo(0)

    // The learner leaves the feed: the clip goes from this phone, with one notice.
    phono.back()
    phono.assertShown(HomeKey)
    awaitGone(deleted)
    library.awaitClipsRemovedNotice(1)
    assertThat(removalNotices()).isEqualTo(1)
    assertThat(detail(other)).isNotNull()
  }

  private fun detail(id: JobId): ClipDetail? = runBlocking { clips.clip(id).first() }

  /** Records every message the app posts from now on ([UserMessages.current] shows each one in turn). */
  private fun recordMessages() {
    recorder.launch { messages.current.collect { message -> message?.let { posted[it.id] = it.kind } } }
  }

  private fun removalNotices(): Int = posted.values.count { it == UserMessageKind.CLIPS_REMOVED }

  /**
   * Waits until the sync engine has heard of the deletion: the job channel's `deleted` event, or two complete listings
   * without the clip (architecture 7.7), which the sync pass asked for at each poll brings when no channel is open. The
   * feed holds the clip, so it stays in the catalogue, marked.
   */
  private fun awaitMarkedDeleted(id: JobId) = runBlocking {
    try {
      withTimeout(SYNC_TIMEOUT) {
        while (true) {
          val detail = checkNotNull(clips.clip(id).first()) { "The clip left this phone while the feed held it" }
          if (detail.deletedOnComputer) break
          sync.syncNow(SyncReason.SYNC_NOW)
          seeder.workDriver.runEnqueued()
          delay(POLL)
        }
      }
    } catch (timedOut: TimeoutCancellationException) {
      throw AssertionError("The sync engine did not hear that ${id.value} was deleted on the computer", timedOut)
    }
  }

  /** Waits until [id] is no longer on this phone. */
  private fun awaitGone(id: JobId) = runBlocking {
    try {
      withTimeout(SYNC_TIMEOUT) { clips.clip(id).first { it == null } }
    } catch (timedOut: TimeoutCancellationException) {
      throw AssertionError("${id.value} was still on this phone after the learner left the feed", timedOut)
    }
  }

  private companion object {
    const val DELETED = "Deleted while it plays"
    const val OTHER = "At the station"
    const val PHRASES = 24
    const val WORDS_PER_PHRASE = 5
    val SYNC_TIMEOUT = 30.seconds
    val POLL = 500.milliseconds
  }
}
