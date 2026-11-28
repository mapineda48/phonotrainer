package com.mapineda48.phonotrainer.baselineprofile.generator

import androidx.benchmark.macro.junit4.BaselineProfileRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.mapineda48.phonotrainer.baselineprofile.AppTags
import com.mapineda48.phonotrainer.baselineprofile.StudyLibrary
import com.mapineda48.phonotrainer.baselineprofile.StudyLibrary.afterInstall
import com.mapineda48.phonotrainer.baselineprofile.awaitHome
import com.mapineda48.phonotrainer.baselineprofile.backToHome
import com.mapineda48.phonotrainer.baselineprofile.launchIntent
import com.mapineda48.phonotrainer.baselineprofile.openChangeFeed
import com.mapineda48.phonotrainer.baselineprofile.openLessonAndBack
import com.mapineda48.phonotrainer.baselineprofile.openTodaysSet
import com.mapineda48.phonotrainer.baselineprofile.swipeShorts
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Records the app's Baseline Profile (architecture 16.5 and 21.6, Android review M9: a sideloaded APK gets no cloud
 * profile) on the `nonMinifiedQa` build, which runs this package only: the first launch with pairing and the first sync
 * (after Macrobenchmark's reinstall, [StudyLibrary]), then cold start to Home with twenty clips, the feed opened from
 * Today's set, a lesson opened from a short, one change across the clips opened from the short's slip (through its page
 * in Learn) and twenty swipes there, then Home again. `./gradlew :app:generateBaselineProfile` (under the GMD lock;
 * its device test task starts the host-side fake computer) writes the result to
 * `app/src/main/generated/baselineProfiles/`, which is committed; `androidx.profileinstaller` installs it with the APK.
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
    openChangeFeed()
    val forward = swipeShorts(SWIPES)
    check(forward > 0) { "the feed had no second page" }
    backToHome()
  }

  private companion object {
    /** Architecture 21.6: "Watch with 20 swipes", in one change of the twenty clips (back at its last short). */
    const val SWIPES = 20
  }
}
