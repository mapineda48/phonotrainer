package com.mapineda48.phonotrainer.baselineprofile

import android.content.Intent
import androidx.benchmark.macro.MacrobenchmarkScope
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.StaleObjectException

/**
 * The critical user journeys of start-up (architecture 21.6; spec NFR-02): cold start to Home, the feed opened from
 * Today's set, a lesson opened from a short's spotlight, shorts swiped (in one change across the clips,
 * [openChangeFeed]). The Baseline Profile generator records them and the benchmarks measure them, so both see the same
 * code paths.
 *
 * They run against the library [StudyLibrary.prepare] leaves: the app paired with the host-side fake computer and its
 * twenty clips on the phone.
 */
internal fun MacrobenchmarkScope.screen() = Screen(device)

/**
 * Home with its catalogue read and the "Your clips" shelf showing the cards of the twenty clips: the moment Home
 * reports itself fully drawn (`HomeRules.fullyDrawn`, which waits for nothing else), which the start-up benchmark's
 * time to full display ends at. Home is still loading meanwhile, so the wait stands still ([Screen.awaitInside]): one
 * scroll brings the shelf's block, there from the first frame, near the top of the page, and the page is then only
 * read until the cards' row appears.
 */
internal fun MacrobenchmarkScope.awaitHome() {
  val screen = screen()
  screen.find(AppTags.HOME_PAGE, Screen.LAUNCH_TIMEOUT_MS)
  screen.awaitInside(AppTags.HOME_PAGE, AppTags.HOME_SHELF_BLOCK, AppTags.HOME_SHELF_ROW, Screen.LAUNCH_TIMEOUT_MS)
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
  screen.find(AppTags.FEED_POSITION)
  // "Continue" resumes where the learner stopped, which may be one of the set's questions: back to its shorts.
  leaveQuestions(screen)
  dismissCoachMarks(screen)
}

/**
 * Swipes the feed [count] times between its shorts: forward to its last short, back to its first, and so on, each
 * swipe returning when the header's position changed (the next short is current). In Today's set the questions, after
 * its shorts, take an answer before the feed goes on (F-08), so no swipe enters them. Returns how many swipes went
 * forward.
 */
internal fun MacrobenchmarkScope.swipeShorts(count: Int): Int {
  val screen = screen()
  var up = true
  var forward = 0
  repeat(count) {
    // A question's header reads "Question 1 of 5", which would pass for a short's position: never read it as one.
    leaveQuestions(screen)
    // The header says "3 of 5" on a short of a set, "3 / 20" on one of a change.
    val (number, of) = numbers(screen.text(AppTags.FEED_POSITION)).takeIf { it.size == 2 }
      ?: screen.fail("the feed's position is \"${screen.text(AppTags.FEED_POSITION)}\", not a short's")
    if (of < 2) screen.fail("the feed has one short: there is nothing to swipe to")
    if (up && number >= of) up = false
    if (!up && number <= 1) up = true
    swipe(screen, up)
    if (up) forward++
  }
  return forward
}

/**
 * One swipe on the pager (up: the next short), returning when the header's position changed. Under load the emulator
 * sometimes drops a gesture (the pager never sees it), so a swipe that moved nothing within a few seconds is made again,
 * unless the position changed in the meantime (a gesture taken late): a second swipe would then move the feed twice.
 * A feed that moved twice anyway, onto one of the set's questions, is brought back by [swipeShorts].
 */
private fun swipe(screen: Screen, up: Boolean) {
  val before = checkNotNull(screen.text(AppTags.FEED_POSITION)) { "the feed's position is not on screen" }
  val moved = { screen.text(AppTags.FEED_POSITION).let { it != null && it != before } }
  repeat(SWIPE_ATTEMPTS) { attempt ->
    if (attempt > 0 && screen.holds(0, moved)) return
    val bounds = screen.find(AppTags.FEED_PAGER).visibleBounds
    val x = bounds.centerX()
    // The upper part of a card is its media, which takes no gesture of its own.
    val low = bounds.top + bounds.height() * 3 / 5
    val high = bounds.top + bounds.height() / 5
    if (up) screen.device.swipe(x, low, x, high, SWIPE_STEPS) else screen.device.swipe(x, high, x, low, SWIPE_STEPS)
    if (screen.holds(SWIPE_MOVE_MS, moved)) return
  }
  screen.fail("the feed did not move ${if (up) "forward" else "back"} from \"$before\" after $SWIPE_ATTEMPTS swipes")
}

/**
 * What the current page shows once only one kind of page is on screen: [AppTags.CAPTIONS] (a short's) or
 * [AppTags.QUESTION]. The header's position changes when the pager settles on a page, in the same state as the page's
 * own parts (the short's coach mark among them).
 */
private fun pageContent(screen: Screen): String {
  var content: String? = null
  screen.waitUntil("a short's captions or a question, alone on screen") {
    val captions = screen.has(AppTags.CAPTIONS)
    val question = screen.has(AppTags.QUESTION)
    content = when {
      captions && !question -> AppTags.CAPTIONS
      question && !captions -> AppTags.QUESTION
      else -> null
    }
    content != null
  }
  return checkNotNull(content)
}

/** Back to the set's shorts with the header's Previous while the feed stands on one of the set's questions. */
private fun leaveQuestions(screen: Screen) {
  while (pageContent(screen) == AppTags.QUESTION) {
    moved(screen, "back from a question") { screen.settled(AppTags.FEED_PREVIOUS).click() }
  }
}

/** Runs [action] and returns once the feed header's position changed. */
private fun moved(screen: Screen, how: String, action: () -> Unit) {
  val before = screen.text(AppTags.FEED_POSITION)
  action()
  screen.waitUntil("the feed moved $how from \"$before\"", seen = { screen.text(AppTags.FEED_POSITION).orEmpty() }) {
    screen.text(AppTags.FEED_POSITION).let { it != null && it != before }
  }
}

/**
 * Opens the lesson of the current short's spotlight word (its slip, as a sheet), waits until it shows its word (the
 * lesson read, not its placeholder) and closes it with Back.
 */
internal fun MacrobenchmarkScope.openLessonAndBack() {
  val screen = screen()
  screen.settled(AppTags.SLIP).click()
  screen.find(AppTags.LESSON_WORD, Screen.LAUNCH_TIMEOUT_MS)
  closeLesson()
}

/**
 * Taps the current short's slip and returns once its lesson shows its word, the time between the two traced in this
 * test's process as [section] ([Screen.timed]; the lesson benchmark reads it).
 */
internal fun MacrobenchmarkScope.openLessonTimed(section: String) {
  val screen = screen()
  val slip = screen.settled(AppTags.SLIP)
  check(!screen.has(AppTags.LESSON_SHEET)) { "a lesson is already open" }
  screen.timed(section, AppTags.LESSON_WORD, Screen.LAUNCH_TIMEOUT_MS) { slip.click() }
}

/** Closes the open lesson with Back and returns once the feed is back. */
internal fun MacrobenchmarkScope.closeLesson() {
  val screen = screen()
  device.pressBack()
  screen.waitUntil("the lesson closed") { !screen.has(AppTags.LESSON_SHEET) && screen.has(AppTags.FEED_PAGER) }
}

/**
 * One change across the clips, opened as a learner reaches it from a short: the slip's change chip, the change's page
 * in Learn, "Watch examples". Today's set holds the shorts that were on the phone when Home first asked for it (F-08-AC3:
 * during the first sync that may be a single one), while the change of a short of the twenty identical clips has a
 * short in each of them, and no questions; so the swipes run there, on the same shorts every run. Returns once the feed
 * names the change and shows a short.
 */
internal fun MacrobenchmarkScope.openChangeFeed() {
  val screen = screen()
  var mode: String? = null
  screen.waitUntil("the feed's mode read") { screen.wordsNow(AppTags.FEED_MODE_PICKER).also { mode = it } != null }
  screen.settled(AppTags.CHANGE_CHIP).click()
  screen.find(AppTags.PHENOMENON_LIST, Screen.LAUNCH_TIMEOUT_MS)
  screen.tap(AppTags.PHENOMENON_LIST, AppTags.PHENOMENON_EXAMPLES, Screen.LAUNCH_TIMEOUT_MS)
  screen.waitUntil(
    "the feed showing the change, not \"$mode\"",
    Screen.LAUNCH_TIMEOUT_MS,
    seen = { screen.words(AppTags.FEED_MODE_PICKER) },
  ) {
    screen.wordsNow(AppTags.FEED_MODE_PICKER).let { it != null && it.isNotEmpty() && it != mode } &&
      screen.has(AppTags.FEED_POSITION)
  }
  leaveQuestions(screen)
  dismissCoachMarks(screen)
}

/**
 * Forgets the device log's lines so far, so that [awaitFullyDrawn] reads only those of the next launch. The managed
 * device's ActivityTaskManager does not write its "Fully drawn" line to the system buffer alone (a wait that read only
 * that buffer never saw it), so [LOG_BUFFERS] names the main one too.
 */
internal fun MacrobenchmarkScope.forgetDeviceLog() {
  device.executeShellCommand("logcat $LOG_BUFFERS -c")
}

/**
 * Returns once the system has logged the app's activity as fully drawn (ActivityTaskManager's "Fully drawn
 * <component>: +1s639ms", written when the app calls `reportFullyDrawn`), reading the device log, not the app's
 * screen: nothing this wait does runs in the app's process, so a time measured to that report (a cold start's time to
 * full display) holds none of the test's gestures or screen reads. Call [forgetDeviceLog] before the launch.
 */
internal fun MacrobenchmarkScope.awaitFullyDrawn() {
  val screen = screen()
  val line = "$FULLY_DRAWN_LINE ${AppTags.APP}/"
  screen.waitUntil("the device log's \"$line\" line", Screen.LAUNCH_TIMEOUT_MS) {
    device.executeShellCommand("logcat -d $LOG_BUFFERS -s ActivityTaskManager:I").contains(line)
  }
}

/** Home again, from its tab in the bottom bar. */
internal fun MacrobenchmarkScope.backToHome() {
  val screen = screen()
  screen.settled(AppTags.TAB_HOME).click()
  screen.find(AppTags.HOME_PAGE, Screen.LAUNCH_TIMEOUT_MS)
}

/**
 * Dismisses the first visit's coach marks one by one ("Got it"), as a learner does (spec F-01 item 4). Whether one
 * shows is read from the screen once the current short's captions are there: its mark comes in the same state. Each
 * "Got it" returns once its mark gave way to the next one (other words) or to none, seen on two reads in a row: the
 * playing short changes the screen all the time, and a read it spoiled must not pass for a change (a second tap on a
 * mark that is still going away would do nothing).
 */
private fun dismissCoachMarks(screen: Screen) {
  check(pageContent(screen) == AppTags.CAPTIONS) { "the feed is not on a short" }
  repeat(COACH_MARKS) {
    if (!screen.has(AppTags.COACH_GOT_IT)) return
    var mark: String? = null
    screen.waitUntil("the coach mark read") { screen.wordsNow(AppTags.COACH).also { mark = it } != null }
    screen.settled(AppTags.COACH_GOT_IT).click()
    var reads = 0
    screen.waitUntil("the coach mark \"$mark\" dismissed", seen = { screen.words(AppTags.COACH) }) {
      val gone = try {
        when (val now = screen.wordsNow(AppTags.COACH)) {
          null -> !screen.has(AppTags.COACH_GOT_IT)
          else -> now.isNotEmpty() && now != mark
        }
      } catch (changed: StaleObjectException) {
        false
      }
      reads = if (gone) reads + 1 else 0
      reads >= 2
    }
  }
  if (screen.has(AppTags.COACH_GOT_IT)) screen.fail("a coach mark is still on screen after $COACH_MARKS")
}

/** The launcher's intent for the app, as a learner starts it. */
internal fun launchIntent(): Intent {
  val context = InstrumentationRegistry.getInstrumentation().context
  val launch = checkNotNull(context.packageManager.getLaunchIntentForPackage(AppTags.APP)) {
    "${AppTags.APP} has no launcher activity"
  }
  return launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
}

/** How ActivityTaskManager's log line of a reported full display begins (`ActivityMetricsLogger`). */
private const val FULLY_DRAWN_LINE = "Fully drawn"

/** The log buffers [awaitFullyDrawn] reads and [forgetDeviceLog] clears (`logcat` reads them by default). */
private const val LOG_BUFFERS = "-b main -b system"

/** About 50 ms of finger travel: a deliberate swipe, not a fling across several shorts. */
private const val SWIPE_STEPS = 10
private const val SWIPE_ATTEMPTS = 3

/** A swipe that the pager took has settled on its new short well within this (the feed's snap is 300 ms). */
private const val SWIPE_MOVE_MS = 5_000L

/** Watch's coach marks (swipe, tap a word, hold for slow, the marks), each shown once (spec F-01 item 4). */
private const val COACH_MARKS = 4
