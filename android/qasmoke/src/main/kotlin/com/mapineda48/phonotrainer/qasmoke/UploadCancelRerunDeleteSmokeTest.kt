package com.mapineda48.phonotrainer.qasmoke

import androidx.test.ext.junit.runners.AndroidJUnit4
import com.google.common.truth.Truth.assertWithMessage
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Server-contract 12's smoke against the real server code, from the upload on, on the unmodified `qa` APK (work-plan
 * WP-19's proof; architecture 21.6): a synthetic two-second WAV shared in and uploaded is cancelled from its request's
 * page while the host-side fake computer analyzes it, until the computer's `cancelled` reaches the phone; "Try again"
 * re-runs it; on Requests the re-run is cancelled the same way, then removed, which deletes it from this phone and
 * from the computer, whose job count is back where it was; and Settings > Your computer > "Forget this computer…"
 * unpairs. Pairing, probing, listing, downloading and verifying are [SyncAndWatchSmokeTest]'s.
 *
 * On the minified app this crosses the cancel, re-run and delete calls with their bodies and serializers, the
 * request queue's operations and their work, the cancel and remove confirmations of both the request's page and
 * Requests, and the forget with its unpair call. The phone forgets the computer whether or not that call succeeds (spec
 * F-22), so the unpair is seen on the computer's side: the harness's count of paired phones that are not revoked drops
 * by one (each earlier test paired a phone of its own, which stays paired there).
 */
@RunWith(AndroidJUnit4::class)
class UploadCancelRerunDeleteSmokeTest {
  private val robot = QaRobot()

  @Test
  fun anUploadIsCancelledRerunCancelledAgainAndDeletedThenTheComputerIsForgotten() {
    val computer = HostComputer.computer()
    robot.pairFromFirstLaunch(computer)
    val jobsBefore = HostComputer.jobs()
    val phonesPaired = HostComputer.phones()
    assertWithMessage("paired phones on the computer, this one included").that(phonesPaired).isAtLeast(1)

    // The upload, from its request's page: cancelled while the computer has it, then "Try again", which the computer
    // answers with a new job in place of the cancelled one.
    robot.shareTheSyntheticRecording()
    robot.openTheRequestInProgress(QaRobot.PROGRESS_TIMEOUT_MS)
    cancelUntilCancelled("the upload")
    assertJobs(jobsBefore + 1, "with the cancelled upload")
    robot.tapWhenEnabled(null, AppTags.requestAction(TRY_AGAIN), why = ::state)

    // The re-run, on Requests (Home's status card opens it while a request is on the computer): cancelled the same
    // way, then removed, which takes it off this phone and its cancelled job off the computer.
    robot.backTo(AppTags.HOME)
    robot.tap(AppTags.HOME_PAGE, AppTags.SEE_REQUESTS, OFFERED_TIMEOUT_MS)
    robot.find(AppTags.REQUESTS)
    cancelUntilCancelled("the re-run")
    assertJobs(jobsBefore + 1, "with the cancelled re-run, which replaced the upload's")
    robot.tapWhenEnabled(null, AppTags.requestAction(REMOVE), why = ::state)
    robot.confirmDialog(robot.string("requests_remove_confirm"), anchor = robot.string("requests_remove_body_job"))
    robot.waitUntil("the request gone from Requests") {
      (robot.has(AppTags.REQUESTS_LIST) || robot.has(AppTags.REQUESTS_EMPTY)) &&
        !robot.hasPrefixed(AppTags.REQUEST_CARD_PREFIX)
    }
    val jobsNow = { "${HostComputer.jobs()} jobs" }
    robot.waitUntil("the computer back at $jobsBefore jobs", DELETE_TIMEOUT_MS, jobsNow) {
      HostComputer.jobs() == jobsBefore
    }

    // Gone from the Library's "In progress" too, while the Library lists the computer's clips.
    robot.backTo(AppTags.HOME)
    robot.tap(AppTags.HOME_PAGE, AppTags.HOME_LIBRARY)
    robot.scrollTo(AppTags.LIBRARY_LIST, AppTags.libraryRow(computer.seededClip), SYNC_TIMEOUT_MS)
    assertWithMessage("a request in progress").that(robot.hasPrefixed(AppTags.LIBRARY_REQUEST_PREFIX)).isFalse()

    // Unpaired: Settings > Your computer, connected (so the forget calls the computer), "Forget this computer…".
    robot.backTo(AppTags.HOME)
    robot.tap(AppTags.HOME_PAGE, AppTags.HOME_SETTINGS)
    robot.find(AppTags.SETTINGS)
    robot.tap(AppTags.SETTINGS_PAGE, AppTags.SETTINGS_COMPUTER)
    robot.find(AppTags.YOUR_COMPUTER)
    val connected = robot.string("connection_connected", MARK).substringBefore(MARK)
    robot.waitUntil("\"$connected…\"", CONNECTED_TIMEOUT_MS, seen = { robot.words(AppTags.CONNECTION_STATUS) }) {
      robot.phrases(robot.scrollTo(AppTags.COMPUTER_LIST, AppTags.CONNECTION_STATUS)).any { it.startsWith(connected) }
    }
    robot.tap(AppTags.COMPUTER_LIST, AppTags.COMPUTER_FORGET)
    robot.confirmDialog(robot.string("computer_forget_confirm"))
    robot.scrollTo(AppTags.COMPUTER_LIST, AppTags.COMPUTER_FORGOTTEN)
    robot.scrollTo(AppTags.COMPUTER_LIST, AppTags.COMPUTER_NONE)
    // The unpair reached the computer: it revoked this phone.
    val phonesNow = { "${HostComputer.phones()} paired phones" }
    robot.waitUntil("the computer at ${phonesPaired - 1} paired phones", UNPAIR_TIMEOUT_MS, phonesNow) {
      HostComputer.phones() == phonesPaired - 1
    }
  }

  /**
   * On the request's page or on Requests (one request): "Cancel" once the computer has [what] (sent, in line or
   * analyzing), "Stop analyzing" in its dialog, then the request's state says "Cancelled": the computer's `cancelled`
   * reached the phone. When the analysis ends first (the harness's take 30 s) "Cancel" never shows, and the failure
   * says the request's state instead.
   */
  private fun cancelUntilCancelled(what: String) {
    robot.tapWhenEnabled(null, AppTags.requestAction(CANCEL), OFFERED_TIMEOUT_MS) { "$what: ${state()}" }
    robot.confirmDialog(robot.string("requests_cancel_confirm"))
    val cancelled = robot.string("request_failure_cancelled_title")
    robot.waitUntil("$what \"$cancelled\"", CANCELLED_TIMEOUT_MS, seen = ::state) {
      robot.words(robot.scrollTo(null, AppTags.REQUEST_STATE)) == cancelled
    }
  }

  /** How many jobs the fake computer holds: [expected], or the failure says [what] it holds them with. */
  private fun assertJobs(expected: Int, what: String) {
    assertWithMessage("the computer's jobs $what").that(HostComputer.jobs()).isEqualTo(expected)
  }

  /** The request's state line as read ("Analyzing 40 %", "Cancelled"), for a failure message. */
  private fun state(): String = robot.words(AppTags.REQUEST_STATE)

  private companion object {
    // `RequestAction` names, which the action buttons' tags carry.
    const val CANCEL = "CANCEL"
    const val TRY_AGAIN = "TRY_AGAIN"
    const val REMOVE = "REMOVE"

    /** A stand-in for a format's argument, to split a string resource around it. */
    const val MARK = "\u0000"

    /** Until the computer has the upload or its re-run: sending, then the job in line or running. */
    const val OFFERED_TIMEOUT_MS = 60_000L

    /** A cancel lands within one step of the synthetic analysis; the phone hears it on the channel or the listing. */
    const val CANCELLED_TIMEOUT_MS = 60_000L

    /** The queue sends the job's deletion at once while connected. */
    const val DELETE_TIMEOUT_MS = 60_000L

    /** The first sync pass lists the computer's clips. */
    const val SYNC_TIMEOUT_MS = 120_000L

    /** A sync pass may still run after the deletion ("Syncing…"); then the card says "Connected to …". */
    const val CONNECTED_TIMEOUT_MS = 60_000L

    /** The forget sends its unpair call before the page says the computer is forgotten; this is a margin. */
    const val UNPAIR_TIMEOUT_MS = 30_000L
  }
}
