package com.mapineda48.phonotrainer.baselineprofile

import android.content.Intent
import androidx.benchmark.macro.MacrobenchmarkScope
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until

/**
 * The critical user journeys of start-up (architecture 21.6; spec NFR-02): cold start to Home, the feed opened from
 * Today's set, shorts swiped, a lesson opened from a short's spotlight. The Baseline Profile generator records them and
 * the benchmarks measure them, so both see the same code paths.
 *
 * They run against the library [StudyLibrary.prepare] leaves: the app paired with the host-side fake computer and its
 * twenty clips on the phone.
 */
internal fun MacrobenchmarkScope.screen() = Screen(device)

/** Home is drawn with the catalogue read: the "Your clips" shelf of the twenty clips is on screen. */
internal fun MacrobenchmarkScope.awaitHome() {
  val screen = screen()
  screen.find(AppTags.HOME_PAGE, Screen.LAUNCH_TIMEOUT_MS)
  screen.scrollTo(AppTags.HOME_PAGE, AppTags.HOME_SHELF, Screen.LAUNCH_TIMEOUT_MS)
}

/**
 * Today's set card's control ("Start", "Continue", or "Another set" once the set is done): the feed opens, its
 * first-visit coach marks dismissed.
 */
internal fun MacrobenchmarkScope.openTodaysSet() {
  val screen = screen()
  screen.scrollTo(AppTags.HOME_PAGE, AppTags.TODAY_BLOCK, Screen.LAUNCH_TIMEOUT_MS)
  // The set may still be in the making ("Preparing today's set…").
  val control = screen.firstOf(AppTags.TODAY_START, AppTags.TODAY_ANOTHER, timeoutMs = Screen.LAUNCH_TIMEOUT_MS)
  screen.tap(AppTags.HOME_PAGE, control)
  screen.find(AppTags.FEED_PAGER, Screen.LAUNCH_TIMEOUT_MS)
  dismissCoachMarks(screen)
  screen.find(AppTags.FEED_POSITION)
  // "Continue" resumes where the learner stopped, which may be one of the set's questions: back to its shorts.
  while (screen.has(AppTags.QUESTION)) {
    moved(screen, "back from a question") { screen.find(AppTags.FEED_PREVIOUS).click() }
  }
}

/**
 * Swipes the feed [count] times between the shorts of Today's set: forward to its last short, back to its first, and
 * so on, each swipe returning when the header's position changed (the next short is current). The set's questions,
 * after its shorts, take an answer before the feed goes on (F-08), so no swipe enters them. Returns how many swipes
 * went forward.
 */
internal fun MacrobenchmarkScope.swipeShorts(count: Int): Int {
  val screen = screen()
  var up = true
  var forward = 0
  repeat(count) {
    // The header says "3 of 5" on a short of the set.
    val (number, of) = numbers(screen.text(AppTags.FEED_POSITION)).takeIf { it.size == 2 }
      ?: screen.fail("the feed's position is \"${screen.text(AppTags.FEED_POSITION)}\", not a short of the set")
    if (of < 2) screen.fail("Today's set has one short: there is nothing to swipe to")
    if (up && number >= of) up = false
    if (!up && number <= 1) up = true
    swipe(screen, up)
    if (up) forward++
  }
  return forward
}

/**
 * One swipe on the pager (up: the next short), returning when the header's position changed. Under load the emulator
 * sometimes drops a gesture (the pager never sees it), so a swipe that moved nothing within a few seconds is made again.
 */
private fun swipe(screen: Screen, up: Boolean) {
  val before = screen.text(AppTags.FEED_POSITION)
  repeat(SWIPE_ATTEMPTS) {
    val bounds = screen.find(AppTags.FEED_PAGER).visibleBounds
    val x = bounds.centerX()
    // The upper part of a card is its media, which takes no gesture of its own.
    val low = bounds.top + bounds.height() * 3 / 5
    val high = bounds.top + bounds.height() / 5
    if (up) screen.device.swipe(x, low, x, high, SWIPE_STEPS) else screen.device.swipe(x, high, x, low, SWIPE_STEPS)
    if (screen.holds(SWIPE_MOVE_MS) { screen.text(AppTags.FEED_POSITION).let { it != null && it != before } }) return
  }
  screen.fail("the feed did not move ${if (up) "forward" else "back"} from \"$before\" after $SWIPE_ATTEMPTS swipes")
}

/** Runs [action] and returns once the feed header's position changed. */
private fun moved(screen: Screen, how: String, action: () -> Unit) {
  val before = screen.text(AppTags.FEED_POSITION)
  action()
  screen.waitUntil("the feed moved $how from \"$before\"", seen = { screen.text(AppTags.FEED_POSITION).orEmpty() }) {
    screen.text(AppTags.FEED_POSITION).let { it != null && it != before }
  }
}

/** Opens the lesson of the current short's spotlight word (its slip, as a sheet) and closes it with Back. */
internal fun MacrobenchmarkScope.openLessonAndBack() {
  val screen = screen()
  screen.find(AppTags.SLIP).click()
  screen.find(AppTags.LESSON_SHEET, Screen.LAUNCH_TIMEOUT_MS)
  device.pressBack()
  screen.waitUntil("the lesson closed") { !screen.has(AppTags.LESSON_SHEET) && screen.has(AppTags.FEED_PAGER) }
}

/** Back from the feed to Home. */
internal fun MacrobenchmarkScope.backToHome() {
  val screen = screen()
  device.pressBack()
  screen.find(AppTags.HOME_PAGE, Screen.LAUNCH_TIMEOUT_MS)
}

/** Dismisses the first visit's coach marks one by one ("Got it"), as a learner does (spec F-01 item 4). */
private fun dismissCoachMarks(screen: Screen) {
  repeat(COACH_MARKS) {
    val gotIt = screen.device.wait(Until.findObject(By.res(AppTags.COACH_GOT_IT)), COACH_WAIT_MS) ?: return
    gotIt.click()
    screen.device.waitForIdle()
  }
}

/** The launcher's intent for the app, as a learner starts it. */
internal fun launchIntent(): Intent {
  val context = InstrumentationRegistry.getInstrumentation().context
  val launch = checkNotNull(context.packageManager.getLaunchIntentForPackage(AppTags.APP)) {
    "${AppTags.APP} has no launcher activity"
  }
  return launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
}

/** About 50 ms of finger travel: a deliberate swipe, not a fling across several shorts. */
private const val SWIPE_STEPS = 10
private const val SWIPE_ATTEMPTS = 3

/** A swipe that the pager took has settled on its new short well within this (the feed's snap is 300 ms). */
private const val SWIPE_MOVE_MS = 5_000L
private const val COACH_MARKS = 4

/** A coach mark appears with its page; once none shows this soon, there is none. */
private const val COACH_WAIT_MS = 500L
