package com.mapineda48.phonotrainer.baselineprofile

import androidx.benchmark.macro.junit4.BaselineProfileRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.mapineda48.phonotrainer.baselineprofile.StudyLibrary.afterInstall
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Records the app's Baseline Profile (architecture 16.5 and 21.6, Android review M9: a sideloaded APK gets no cloud
 * profile) on the `nonMinifiedQa` build: the first launch with pairing and the first sync (after Macrobenchmark's
 * reinstall, [StudyLibrary]), then cold start to Home with twenty clips, the feed opened from Today's set, twenty swipes and a
 * lesson opened from a short. `./gradlew :app:generateBaselineProfile` (through `with_fake_computer.py`, under the GMD
 * lock) writes the result to `app/src/main/generated/baselineProfiles/`, which is committed; `androidx.profileinstaller`
 * installs it with the APK.
 *
 * No start-up profile is recorded (`includeInStartupProfile`): R8's DEX layout optimization stays off, so the release
 * build's R8 output changes only by the profile.
 */
@RunWith(AndroidJUnit4::class)
class BaselineProfileGenerator {
  @get:Rule
  val rule = BaselineProfileRule()

  // A short file name: the default (class, method and a time stamp) under a worktree's build/outputs/… went past
  // Windows' 260-character path limit, and the managed device's adb pull silently left the profile on the emulator.
  @Test
  fun startUpAndTheFeed() = rule.collect(packageName = AppTags.APP, outputFilePrefix = "app") {
    afterInstall()
    pressHome()
    startActivityAndWait(launchIntent())
    awaitHome()
    openTodaysSet()
    openLessonAndBack()
    val forward = swipeShorts(SWIPES)
    check(forward > 0) { "the feed had no second page" }
    backToHome()
  }

  private companion object {
    /** Architecture 21.6: "Watch with 20 swipes", back and forth within Today's set, so every run fits in it. */
    const val SWIPES = 20
  }
}
