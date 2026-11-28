package com.mapineda48.phonotrainer.qasmoke

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The R8 smoke of a shared file (architecture 21.6: "share a synthetic file into the share sheet, open the request";
 * server-contract 12's synthetic two-second WAV): on the unmodified `qa` APK another app shares a WAV into the share
 * sheet, which copies it into the device queue and uploads it to the host-side fake computer; the request's page
 * follows the synthetic analysis while it runs and ends with the clip on this phone. This crosses the content
 * resolver and the file intake, the upload with its checksum, the job's progress and the sync that brings the result
 * back, all minified.
 */
@RunWith(AndroidJUnit4::class)
class ShareFileSmokeTest {
  private val robot = QaRobot()

  @Test
  fun aSharedRecordingIsUploadedAnalyzedAndComesBackToThePhone() {
    robot.pairFromFirstLaunch(HostComputer.computer())

    // The share sheet: the file is read, then "Analyze" (the computer is connected) adds and sends it.
    robot.share(SyntheticAudioProvider.URI, SyntheticAudioProvider.TYPE)
    robot.find(AppTags.SHARE_SHEET)
    val notice = { "the sheet said: " + robot.words(AppTags.SHARE_NOTICE) }
    robot.waitUntil("the file read", QaRobot.UI_TIMEOUT_MS, seen = notice) {
      robot.has(AppTags.SHARE_PRIMARY)
    }
    robot.tapWhenEnabled(null, AppTags.SHARE_PRIMARY)
    val notNow = robot.string("share_not_now")
    // It says "Added" and closes by itself two seconds later; it may first ask whether to notify (F-23).
    robot.waitUntil("the sheet done", QaRobot.UI_TIMEOUT_MS) {
      robot.device.findObject(By.text(notNow))?.click()
      robot.has(AppTags.SHARE_DONE) || !robot.has(AppTags.SHARE_SHEET)
    }

    // The app: the Library's "In progress" group has the request, and its page follows it.
    robot.launch()
    robot.find(AppTags.HOME)
    robot.tap(AppTags.HOME_PAGE, AppTags.HOME_LIBRARY)
    robot.find(AppTags.LIBRARY)
    val row = robot.findPrefixed(AppTags.LIBRARY_REQUEST_PREFIX, PROGRESS_TIMEOUT_MS)
    (row.findObject(By.res(AppTags.REQUEST_OPEN)) ?: row).click()
    robot.find(AppTags.REQUEST_DETAIL)

    // Its progress: the computer is analyzing it now ("Analyzing · 40 %, now", or "Analyzing, now" before a percent).
    val analyzing = robot.string("detail_milestone_analyzing")
    val now = robot.string("detail_milestone_current", MARK).substringAfter(MARK)
    robot.waitUntil("\"$analyzing\" in progress", PROGRESS_TIMEOUT_MS, seen = { milestone("ANALYZING").toString() }) {
      milestone("ANALYZING").any { it.startsWith(analyzing) && it.endsWith(now) }
    }

    // Then the result comes back: "On this phone, done at 21:18".
    val onPhone = robot.string("detail_milestone_on_phone")
    val done = robot.string("detail_milestone_done", onPhone, MARK).substringBefore(MARK)
    robot.waitUntil("\"$onPhone\" done", BACK_TIMEOUT_MS, seen = { milestone("ON_PHONE").toString() }) {
      milestone("ON_PHONE").any { it.startsWith(done) }
    }
  }

  /** The words of the timeline's milestone [name] (its label for a screen reader among them). */
  private fun milestone(name: String): List<String> = robot.phrases(robot.scrollTo(null, AppTags.milestone(name)))

  private companion object {
    /** A stand-in for a format's argument, to split a string resource around it. */
    const val MARK = "\u0000"

    /** The copy, the upload and the start of the analysis (the harness paces it over 15 s). */
    const val PROGRESS_TIMEOUT_MS = 60_000L

    /** The rest of the analysis, then the sync pass that downloads and verifies the new clip's files. */
    const val BACK_TIMEOUT_MS = 120_000L
  }
}
