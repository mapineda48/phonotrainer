package com.mapineda48.phonotrainer.e2e.library

import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.api.ClipRepository
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.domain.api.SyncController
import com.mapineda48.phonotrainer.core.domain.model.ClipDetail
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.SyncReason
import com.mapineda48.phonotrainer.core.navigation.ClipKey
import com.mapineda48.phonotrainer.core.navigation.ClipTab
import com.mapineda48.phonotrainer.core.navigation.LibraryKey
import com.mapineda48.phonotrainer.core.testing.computer.RecordedCall
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.support.TestSeeder
import com.mapineda48.phonotrainer.feature.library.LibraryTags
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import javax.inject.Inject
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/**
 * A clip deleted on the computer while its Clip page is open (spec F-05 States, 7.9, QT-10; CR-WP08-4), on the real
 * stack: two clips come to this phone through [TestSeeder] (the fake computer, pairing, a sync pass), the computer
 * deletes one while its page shows, and the page says so with its banner, keeps what can be read until the learner
 * leaves, and offers nothing that plays the clip or needs the computer. Back in the Library the clip is gone from this
 * phone with one notice, and the other clip stays.
 */
@HiltAndroidTest
class LibraryDeletionTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  @Inject lateinit var settings: SettingsRepository

  @Inject lateinit var seeder: TestSeeder

  @Inject lateinit var clips: ClipRepository

  @Inject lateinit var sync: SyncController

  private val phono = PhonoRobot(compose)
  private val library = LibraryRobot(compose, phono)

  @Before
  fun setUp() {
    hilt.inject()
    runBlocking { settings.update { it.copy(welcomeDone = true) } }
    phono.launch()
  }

  @After
  fun tearDown() {
    if (phono.isLaunched()) phono.scenario.close()
  }

  @Test
  fun aClipDeletedOnTheComputerWhileItsPageIsOpenStaysUntilTheLearnerLeaves() {
    val (deleted, other) = runBlocking { seeder.seedLibrary(DELETED, OTHER, video = false) }
    library.open()
    library.awaitTotal(2)
    library.scrollTo(deleted)
    library.openClip(deleted)
    phono.assertShown(ClipKey(deleted))
    library.awaitClip(DELETED)
    assertThat(library.hasClipDeletedBanner()).isFalse()
    library.assertClipWatchable()
    library.clipTab(ClipTab.SUMMARY)
    assertThat(library.onPhoneOffers(LibraryTags.REMOVE_FROM_PHONE)).isTrue()

    val hellosBefore = hellos().size
    seeder.computer.deleteJob(deleted)
    awaitMarkedDeleted(deleted)
    assertWithinTheHelloBudget(hellosBefore)

    // F-05 States: the banner, there while the learner still reads "On this phone", and the clip stays until the
    // learner leaves its page (QT-10).
    library.awaitClipDeletedBanner()
    library.clipToTop()
    library.awaitClip(DELETED)
    // The feed has already left its shorts out (spec F-06 States), so nothing on the page opens it.
    assertThat(library.offersWatch()).isFalse()
    // Nothing that needs the computer: "Remove from this phone?" would say the clip stays there.
    assertThat(library.onPhoneOffers(LibraryTags.REMOVE_FROM_PHONE)).isFalse()
    assertThat(library.onPhoneOffers(LibraryTags.KEEP)).isFalse()
    assertThat(detail(deleted)?.deletedOnComputer).isTrue()

    // Leaving the page releases the clip: it is removed from this phone with one notice (spec 7.9).
    phono.back()
    phono.assertShown(LibraryKey)
    library.awaitClipsRemovedNotice(1)
    library.awaitTotal(1)
    assertThat(library.hasRow(deleted)).isFalse()
    library.scrollTo(other)
    assertThat(detail(deleted)).isNull()
    assertThat(detail(other)).isNotNull()
  }

  private fun detail(id: JobId): ClipDetail? = runBlocking { clips.clip(id).first() }

  /**
   * Waits until the sync engine has heard of the deletion: the job channel's `deleted` event, open while the app is in
   * the foreground and connected, marks it at once; without a channel, two complete listings without the clip do
   * (architecture 7.7). The open page holds the clip, so it stays in the catalogue, marked.
   *
   * It waits as `TestSeeder` does (decisions I-23): it releases the work the stack schedules but never the periodic
   * sync, and it asks for one sync pass at a time, the next only once the computer has answered the last one's
   * listing. A pass at every poll said hello to the computer twice a second, and the computer allows 20 a minute on a
   * clock that only the test moves: `429 rate_limited` would have paused the sync before the second listing.
   */
  private fun awaitMarkedDeleted(id: JobId) = runBlocking {
    var listed = listings()
    sync.syncNow(SyncReason.SYNC_NOW)
    try {
      withTimeout(SYNC_TIMEOUT) {
        while (true) {
          val detail = checkNotNull(clips.clip(id).first()) { "The clip left this phone while its page held it open" }
          if (detail.deletedOnComputer) break
          seeder.workDriver.runEnqueued(periodic = false)
          val now = listings()
          if (now > listed) {
            listed = now
            sync.syncNow(SyncReason.SYNC_NOW)
          }
          delay(POLL)
        }
      }
    } catch (timedOut: TimeoutCancellationException) {
      throw AssertionError(
        "The sync engine did not hear that ${id.value} was deleted on the computer (${listings()} listings answered, " +
          "${seeder.computer.openChannels} channels open)",
        timedOut,
      )
    }
  }

  /** The complete listings the computer has answered (`GET /api/phone/library`, server-contract 6.3). */
  private fun listings(): Int =
    seeder.computer.requests.count { it.method == "GET" && it.path == LIBRARY && it.status == HTTP_OK }

  /**
   * The test asked the computer no more than it allows in a minute (decisions I-23). The computer's clock is frozen, so
   * every hello of the test, the seeding's and the pairing's included, falls in the same minute of the computer's rate
   * limit as the wait's: the budget is the whole test's, not the wait's alone.
   */
  private fun assertWithinTheHelloBudget(beforeTheWait: Int) {
    val heard = hellos()
    assertWithMessage("the computer's clock moved during the test, so its hellos fall in more than one minute")
      .that(heard.maxOf { it.atEpochMillis } - heard.minOf { it.atEpochMillis }).isLessThan(RATE_WINDOW_MS)
    assertWithMessage("hellos of the whole test ($beforeTheWait before the wait for the deletion)")
      .that(heard.size).isLessThan(HELLOS_PER_MINUTE)
  }

  /** Every `hello` the computer has heard since this test started it. */
  private fun hellos(): List<RecordedCall> = seeder.computer.requests.filter { it.path == HELLO }

  private companion object {
    const val DELETED = "Ordering coffee"
    const val OTHER = "At the station"
    val SYNC_TIMEOUT = 30.seconds
    val POLL = 200.milliseconds
    const val LIBRARY = "/api/phone/library"
    const val HELLO = "/api/phone/hello"
    const val HTTP_OK = 200

    /** The computer's rate limit for `hello` (server-contract 4.7), per minute of its clock. */
    const val HELLOS_PER_MINUTE = 20
    const val RATE_WINDOW_MS = 60_000L
  }
}
