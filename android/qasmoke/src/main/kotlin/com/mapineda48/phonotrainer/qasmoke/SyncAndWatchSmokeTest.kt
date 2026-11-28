package com.mapineda48.phonotrainer.qasmoke

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import com.google.common.truth.Truth.assertThat
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The R8 smoke against the real server code (architecture 21.6; work-plan WP-19; server-contract 12): the unmodified
 * `qa` APK pairs with the host-side fake computer through its typed address, the sync engine brings the seeded clip to
 * the phone, and its feed plays. On the release-like build this proves what only the minified app can get wrong: the
 * pairing and the signed requests with their serializers, Hilt's graph and its workers, Room, WorkManager's sync and
 * download work, the Navigation 3 keys, and Media3 playing a short.
 */
@RunWith(AndroidJUnit4::class)
class SyncAndWatchSmokeTest {
  private val robot = QaRobot()

  @Test
  fun aPairedPhoneSyncsTheSeededClipAndItsFeedPlays() {
    val computer = HostComputer.computer()
    robot.pairFromFirstLaunch(computer)

    // The catalogue: the Library lists the computer's finished clip once the first sync pass has run.
    robot.tap(AppTags.HOME_PAGE, AppTags.HOME_LIBRARY)
    robot.find(AppTags.LIBRARY)
    val row = robot.scrollTo(AppTags.LIBRARY_LIST, AppTags.libraryRow(computer.seededClip), SYNC_TIMEOUT_MS)
    (row.findObject(By.res(AppTags.CLIP_OPEN)) ?: row).click()

    // The study pack: the Clip page offers "Watch" once its files are downloaded and verified on the phone.
    robot.find(AppTags.CLIP)
    robot.tapWhenEnabled(AppTags.CLIP_LIST, AppTags.CLIP_WATCH, SYNC_TIMEOUT_MS)

    // The feed: the short plays (its audio track is the clock), so its progress moves, and no card says it failed.
    robot.find(AppTags.WATCH)
    robot.find(AppTags.PLAY_PAUSE)
    robot.dismissCoachMarks()
    robot.waitUntil("the short's progress moving", PLAY_TIMEOUT_MS) { (robot.progress(AppTags.PROGRESS) ?: 0f) > 0f }
    assertThat(robot.has(AppTags.WATCH_ERROR)).isFalse()
    // The disc names what a tap does, in the app's own words: "Pause" while it plays, "Play" once the short ended.
    assertThat(robot.words(AppTags.PLAY_PAUSE)).isIn(listOf(robot.string("watch_pause"), robot.string("watch_play")))
  }

  private companion object {
    /** The first sync pass lists the library, then the clip's study pack (four files) is downloaded and verified. */
    const val SYNC_TIMEOUT_MS = 120_000L
    const val PLAY_TIMEOUT_MS = 30_000L
  }
}
