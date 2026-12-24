package com.mapineda48.phonotrainer.qasmoke

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import com.google.common.truth.Truth.assertWithMessage
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The R8 smoke of a request (architecture 21.6; work-plan WP-19; server-contract 12): on the unmodified `qa` APK a
 * link typed into "Add a clip" goes into the device queue (Room), its worker sends it to the host-side fake computer
 * (WorkManager, Hilt's worker factory, the signed client and the request's serializers), and the request's page
 * follows it there: sent, then the computer's own answer. The fake computer's downloader refuses every link before
 * any connection (spec D-36), so the progress ends in the analysis failure with the computer's message, read back
 * from the job the phone follows.
 */
@RunWith(AndroidJUnit4::class)
class LinkRequestSmokeTest {
  private val robot = QaRobot()

  @Test
  fun aLinkGoesToTheComputerAndItsRequestShowsHowFarItGot() {
    robot.pairFromFirstLaunch(HostComputer.computer())

    // "Add a clip" from Home's "Paste a link": the link typed, then "Analyze" (the computer is connected).
    robot.tap(AppTags.HOME_PAGE, AppTags.HOME_ADD_PASTE)
    robot.find(AppTags.ADD_CLIP)
    robot.type(null, AppTags.ADD_LINK, HostComputer.LINK)
    robot.tapWhenEnabled(null, AppTags.ADD_SUBMIT)
    answerTheNotificationQuestion()
    robot.tap(null, AppTags.ADD_SEE_REQUESTS)

    // Requests: the one request, and its page.
    robot.find(AppTags.REQUESTS)
    val card = robot.findPrefixed(AppTags.REQUEST_CARD_PREFIX)
    (card.findObject(By.res(AppTags.REQUEST_OPEN)) ?: card).click()
    robot.find(AppTags.REQUEST_DETAIL)

    // The computer's answer: its downloader refused the link, and the request says so with the computer's words.
    val failed = robot.string("request_failure_processing_title")
    robot.waitUntil("the computer's refusal on the request's page", ANSWER_TIMEOUT_MS, seen = ::cardWords) {
      val detail = robot.scrollTo(null, AppTags.DETAIL_CARD)
      val state = detail.findObject(By.res(AppTags.REQUEST_STATE))?.let(robot::words).orEmpty()
      val body = detail.findObject(By.res(AppTags.REQUEST_BODY))?.let(robot::words).orEmpty()
      state == failed && HostComputer.REFUSAL in body
    }

    // How far it got: the timeline says it was sent to the computer, with its time ("Sent to your computer, done at
    // 21:18", the milestone's label for a screen reader).
    val sent = robot.string("detail_milestone_sent")
    val sentDone = robot.string("detail_milestone_done", sent, MARK).substringBefore(MARK)
    val milestone = robot.phrases(robot.scrollTo(null, AppTags.milestone("SENT")))
    assertWithMessage("the SENT milestone's words $milestone").that(milestone.any { it.startsWith(sentDone) }).isTrue()
  }

  /** The request's state card as read, for a failure message. */
  private fun cardWords(): String = robot.words(AppTags.DETAIL_CARD)

  /**
   * After a first request the app may ask whether to notify (its own dialog, F-23); notifications are already
   * allowed, so "Not now" keeps the run free of the system's dialog either way.
   */
  private fun answerTheNotificationQuestion() {
    robot.waitUntil("the request added", QaRobot.UI_TIMEOUT_MS) {
      robot.has(AppTags.ADD_DONE) || robot.has(AppTags.ADD_QUESTION)
    }
    if (robot.has(AppTags.ADD_QUESTION)) {
      val notNow = robot.string("add_not_now")
      checkNotNull(robot.device.findObject(By.text(notNow))) { "the question has no \"$notNow\"" }.click()
    }
    robot.find(AppTags.ADD_DONE)
  }

  private companion object {
    /** A stand-in for the time in "Sent to your computer, done at 10:42", whose words before it are compared. */
    const val MARK = "\u0000"

    /**
     * The queue sends the link once it is saved, and the fake computer fails the download at once; the phone learns it
     * from the job channel or its listing.
     */
    const val ANSWER_TIMEOUT_MS = 90_000L
  }
}
