package com.mapineda48.phonotrainer.e2e.flows

import androidx.compose.ui.test.hasText
import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.R as AppR
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.navigation.ClipKey
import com.mapineda48.phonotrainer.core.navigation.ClipTab
import com.mapineda48.phonotrainer.core.navigation.LibraryKey
import com.mapineda48.phonotrainer.core.navigation.WatchKey
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.e2e.library.LibraryRobot
import com.mapineda48.phonotrainer.e2e.watch.WatchRobot
import com.mapineda48.phonotrainer.feature.library.LibraryTags
import dagger.hilt.android.testing.HiltAndroidTest
import org.junit.Test

/**
 * A deletion on the computer while the clip is being watched (work-plan WP-19 Proof; spec QT-10, 7.9, F-05 States
 * "Deleted on the computer while open", F-06 States; architecture 7.7, `ClipLease`), on the whole real stack and this
 * test's fake computer.
 *
 * The learner opens a clip's page and watches it. The computer deletes it while its short plays: the sync engine hears
 * of it, the short keeps playing and the clip stays on this phone. Back on the clip's page, still open, the banner says
 * it stays until the learner leaves the page, and nothing there contradicts it: nothing plays the clip or needs the
 * computer, and no notice says it was removed. Back in the Library the learner has left both the page and the feed (the
 * Watch tab is no longer shown), so the clip is removed with one notice and its row goes; the other clip stays and
 * plays. Only the computer's address was contacted (X-AC1).
 *
 * The removal in the Library needs the feed to let go of the clip once Watch is no longer shown (change request
 * CR-WATCH-LEASE to WP-17): until then the Watch tab's ViewModel, which lives as long as the process (architecture
 * 16.2), keeps its lease and the clip stays in the Library indefinitely.
 */
@HiltAndroidTest
class DeletedWhileWatchingFlowTest : FlowTest() {
  @Test
  fun aClipDeletedOnTheComputerWhileItPlaysStaysUntilTheLearnerLeavesItsPageAndTheFeedThenGoesWithOneNotice() {
    var deleted = JobId("")
    var other = JobId("")
    start {
      deleted = seeder.seedAudioClip(DELETED, CLIP_DATA)
      other = seeder.seedAudioClip(OTHER, CLIP_DATA)
    }
    val library = LibraryRobot(compose, phono)
    val watch = WatchRobot(compose, phono)

    // The clip's page, then its "Watch": the feed plays its first short.
    library.open()
    library.awaitTotal(2)
    library.scrollTo(deleted)
    library.openClip(deleted)
    phono.assertShown(ClipKey(deleted))
    library.awaitClip(DELETED)
    library.clipWatch()
    phono.assertShown(WatchKey())
    watch.waitForPosition(1)
    watch.dismissCoachMarks()
    watch.waitForPlaying(true)

    // The computer deletes it while it plays (the browser's "Delete"), and the sync engine hears of it.
    computer.deleteJob(deleted)
    driveUntil("The sync engine hearing that the clip was deleted") {
      checkNotNull(detail(deleted)) { "The clip left this phone while its short was open in the feed (QT-10)" }
        .deletedOnComputer
    }

    // QT-10: the open short keeps playing, the clip stays on this phone, and nothing says it is gone.
    watch.waitForPlaying(true)
    assertThat(watch.current()).isEqualTo(1)
    assertThat(detail(deleted)).isNotNull()
    assertThat(removedNotices()).isEqualTo(0)

    // Back from the feed: the clip's page its "Watch" came from, with the banner, and nothing on the page contradicts
    // it (F-05 States).
    phono.back()
    phono.assertShown(ClipKey(deleted))
    library.awaitClipDeletedBanner()
    library.clipToTop()
    library.awaitClip(DELETED)
    assertThat(library.offersWatch()).isFalse()
    library.clipTab(ClipTab.SUMMARY)
    assertThat(library.onPhoneOffers(LibraryTags.REMOVE_FROM_PHONE)).isFalse()
    assertThat(library.onPhoneOffers(LibraryTags.KEEP)).isFalse()
    assertThat(removedNotices()).isEqualTo(0)
    assertThat(detail(deleted)?.deletedOnComputer).isTrue()

    // Back from the clip's page: the Library. The learner has left the page and the feed (the Watch tab is not shown),
    // so the clip is removed from this phone with one notice (spec 7.9, QT-10) and its row goes (F-05 States).
    phono.back()
    phono.assertShown(LibraryKey)
    driveUntil("The clip leaving this phone once the learner left its page and the feed (QT-10)", syncPass = false) {
      detail(deleted) == null
    }
    library.awaitClipsRemovedNotice(1)
    library.awaitTotal(1)
    assertThat(library.hasRow(deleted)).isFalse()
    assertThat(removedNotices()).isAtMost(1)

    // The other clip stays, and its "Watch" plays it.
    library.scrollTo(other)
    library.openClip(other)
    library.awaitClip(OTHER)
    library.clipWatch()
    phono.assertShown(WatchKey())
    watch.waitForPosition(1)
    watch.waitForPlaying(true)
    assertThat(detail(other)).isNotNull()
    assertThat(removedNotices()).isAtMost(1)

    assertOnlyTheComputerWasContacted()
  }

  /** How many "… deleted on your computer was removed from this phone." notices are on screen now. */
  private fun removedNotices(): Int =
    compose.onAllNodes(hasText(plural(AppR.plurals.message_clips_removed, 1, 1)), useUnmergedTree = true)
      .fetchSemanticsNodes().size

  private companion object {
    const val DELETED = "Ordering coffee"
    const val OTHER = "At the station"

    /** WP-12's synthetic analysis, a clip of many shorts with a silent mix as long as it (TestSeeder). */
    val CLIP_DATA = FixtureClips.synthetic(words = 300, phrases = 60)
  }
}
