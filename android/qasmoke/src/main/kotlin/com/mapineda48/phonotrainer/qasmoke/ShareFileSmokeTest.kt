package com.mapineda48.phonotrainer.qasmoke

import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The R8 smoke of a shared file (architecture 21.6: "share a synthetic file into the share sheet, open the request";
 * server-contract 12's synthetic two-second WAV): on the unmodified `qa` APK another app shares a WAV into the share
 * sheet, which copies it into the device queue and uploads it to the host-side fake computer; the request's page
 * follows the synthetic analysis and ends with the clip on this phone. This crosses the content resolver and the file
 * intake, the upload with its checksum, the job's progress and the sync that brings the result back, all minified.
 */
@RunWith(AndroidJUnit4::class)
class ShareFileSmokeTest {
  private val robot = QaRobot()

  @Test
  fun aSharedRecordingIsUploadedAnalyzedAndComesBackToThePhone() {
    robot.pairFromFirstLaunch(HostComputer.computer())

    // The share sheet: the file is read, then "Analyze" (the computer is connected) adds and sends it.
    robot.shareTheSyntheticRecording()

    // The app: the Library's "In progress" group has the request, and its page follows it.
    robot.openTheRequestInProgress(QaRobot.PROGRESS_TIMEOUT_MS)

    // The computer's analysis reached the phone: "Analyzing · 40 %, now" while it runs, or "Analyzing, done at 21:18"
    // once it is over. The harness times the analysis, so the page may open on either.
    val analyzing = robot.string("detail_milestone_analyzing")
    val now = robot.string("detail_milestone_current", MARK).substringAfter(MARK)
    val analyzed = robot.string("detail_milestone_done", analyzing, MARK).substringBefore(MARK)
    val seen = { milestone("ANALYZING").toString() }
    robot.waitUntil("\"$analyzing\" in progress or done", QaRobot.PROGRESS_TIMEOUT_MS, seen) {
      milestone("ANALYZING").any { (it.startsWith(analyzing) && it.endsWith(now)) || it.startsWith(analyzed) }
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

    /** The rest of the analysis (the harness paces it over 30 s), then the sync that brings and verifies the clip. */
    const val BACK_TIMEOUT_MS = 120_000L
  }
}
