package com.mapineda48.phonotrainer.e2e.a11y

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.navigation3.runtime.NavKey
import com.mapineda48.phonotrainer.core.domain.api.RequestRepository
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.domain.api.SyncController
import com.mapineda48.phonotrainer.core.domain.model.ClipSort
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.RequestAction
import com.mapineda48.phonotrainer.core.domain.model.SyncReason
import com.mapineda48.phonotrainer.core.navigation.ClipKey
import com.mapineda48.phonotrainer.core.navigation.ClipTab
import com.mapineda48.phonotrainer.core.navigation.ConnectKey
import com.mapineda48.phonotrainer.core.navigation.ConnectMode
import com.mapineda48.phonotrainer.core.navigation.ConnectionDetailsKey
import com.mapineda48.phonotrainer.core.navigation.FeedStart
import com.mapineda48.phonotrainer.core.navigation.HomeKey
import com.mapineda48.phonotrainer.core.navigation.LessonKey
import com.mapineda48.phonotrainer.core.navigation.LibraryKey
import com.mapineda48.phonotrainer.core.navigation.PracticeKey
import com.mapineda48.phonotrainer.core.navigation.RequestDetailKey
import com.mapineda48.phonotrainer.core.navigation.RequestsKey
import com.mapineda48.phonotrainer.core.navigation.SavedKey
import com.mapineda48.phonotrainer.core.navigation.StorageKey
import com.mapineda48.phonotrainer.core.navigation.WatchKey
import com.mapineda48.phonotrainer.core.navigation.YourComputerKey
import com.mapineda48.phonotrainer.core.testing.computer.ClipContentProvider
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.core.testing.fixtures.AnalysisFixtures
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.UiTags
import com.mapineda48.phonotrainer.core.ui.component.ClipCardTags
import com.mapineda48.phonotrainer.core.ui.component.QuestionTags
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.connect.ConnectRobot
import com.mapineda48.phonotrainer.e2e.di.FakeDiscovery
import com.mapineda48.phonotrainer.e2e.lesson.LessonRobot
import com.mapineda48.phonotrainer.e2e.practice.PracticeRobot
import com.mapineda48.phonotrainer.e2e.requests.RequestsRobot
import com.mapineda48.phonotrainer.e2e.support.TestSeeder
import com.mapineda48.phonotrainer.e2e.watch.WatchRobot
import com.mapineda48.phonotrainer.feature.connect.ConnectTags
import com.mapineda48.phonotrainer.feature.connect.R as ConnectR
import com.mapineda48.phonotrainer.feature.home.HomeTags
import com.mapineda48.phonotrainer.feature.lesson.LessonStep
import com.mapineda48.phonotrainer.feature.lesson.LessonTags
import com.mapineda48.phonotrainer.feature.library.LibraryTags
import com.mapineda48.phonotrainer.feature.library.RowMenuItem
import com.mapineda48.phonotrainer.feature.practice.PracticeTags
import com.mapineda48.phonotrainer.feature.requests.RequestsTags
import com.mapineda48.phonotrainer.feature.settings.SettingsTags
import com.mapineda48.phonotrainer.feature.watch.WatchTags
import com.mapineda48.phonotrainer.shell.ShellTags
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import java.util.concurrent.TimeUnit
import javax.inject.Inject
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.rules.Timeout

/**
 * The accessibility sweep (work-plan WP-19, SC-12 automated) of every state that needs a computer: clips, a paired
 * computer and requests brought through the real stack ([TestSeeder]: the fake computer, pairing, a sync pass, the
 * indexer), then each destination with its dialogs and sheets audited by `A11yAudit`'s scrolling audit. One test per
 * destination; a failure names the state. The data is seeded so that each state a test names shows, and the test waits
 * for it: none is audited only if it happens to show. [UnpairedSweepTest] has the states of a phone that never paired,
 * and the notification question (answered here before the app starts, so it never covers another state).
 */
@OptIn(ExperimentalTestApi::class)
@HiltAndroidTest
class SeededSweepTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  /** A stuck test gives the one managed device of this computer back (work-plan 1.2). */
  @get:Rule(order = 2)
  val timeout: Timeout = Timeout.builder().withTimeout(LIMIT_S, TimeUnit.SECONDS).withLookingForStuckThread(true).build()

  @Inject lateinit var settings: SettingsRepository

  @Inject lateinit var seeder: TestSeeder

  @Inject lateinit var queue: RequestRepository

  @Inject lateinit var sync: SyncController

  @Inject lateinit var discovery: FakeDiscovery

  private val phono = PhonoRobot(compose)
  private val sweep = SweepRobot(compose, phono)

  private fun start() {
    hilt.inject()
    runBlocking { settings.update { it.copy(welcomeDone = true, notificationsAsked = true) } }
  }

  /** Clips with every change (WP-12's synthetic analysis), on the computer and then on this phone. */
  private fun clips(vararg titles: String): List<JobId> {
    seeder.computer.clips = FixtureClips.synthetic(words = WORDS, phrases = PHRASES)
    return runBlocking { seeder.seedLibrary(*titles, video = false) }
  }

  private fun show(key: NavKey) {
    phono.open(key)
    phono.assertShown(key)
  }

  @After
  fun tearDown() {
    if (phono.isLaunched()) phono.scenario.close()
  }

  @Test
  @Sweeps(HomeKey::class)
  fun homeWithClips() {
    start()
    val ids = clips("Ordering coffee", "At the station")
    phono.launch()
    sweep.waitForTag(HomeTags.shelfCard(ids.first()), SYNC_WAIT_MS)
    sweep.waitForTag(HomeTags.TODAY_START)
    sweep.audit("Home, with clips")
    val card = hasTestTag(ClipCardTags.OPEN) and hasAnyAncestor(hasTestTag(HomeTags.shelfCard(ids.first())))
    sweep.customAction(card, sweep.words(UiR.string.clip_more_short))
    sweep.waitForTag(HomeTags.SHELF_MENU_WATCH)
    sweep.audit("Home, a shelf card's menu")
    sweep.assertClean()
  }

  @Test
  @Sweeps(WatchKey::class)
  fun watchFeed() {
    start()
    val id = runBlocking { seeder.seedAudioClip("A short walk", withUptalk(words = 40, phrases = 8)) }
    phono.launch()
    val watch = WatchRobot(compose, phono)

    // Today's set first, while every short is new: the coach marks of a first visit (spec F-01 item 4) over its first
    // short, then, after its shorts, its questions (spec F-08 item 5).
    phono.open(WatchKey(FeedStart.TodaySet))
    sweep.waitForTag(WatchTags.POSITION)
    sweep.pauseTheShortOnceItPlays()
    auditEachCoachMark()
    // Short by short to the questions, by the click action (as TalkBack's double-tap does).
    repeat(SET_GUARD) {
      if (sweep.has(WatchTags.QUESTION) || !sweep.has(WatchTags.NEXT)) return@repeat
      compose.onNode(hasTestTag(WatchTags.NEXT)).performSemanticsAction(SemanticsActions.OnClick)
      compose.waitForIdle()
    }
    sweep.waitForTag(WatchTags.QUESTION)
    sweep.audit("Watch, a question of today's set")

    // The feed in order: a short, its uptalk chip's "What's this?" (spec F-14), and the sheets it opens.
    phono.resetStacks()
    watch.openInOrder(id)
    watch.dismissCoachMarks()
    sweep.pauseTheShort()
    sweep.audit("Watch, a short")
    sweep.activate(onCurrentPage(watch, UiTags.EXPLAIN_BUTTON))
    val explainSheet = hasTestTag(UiTags.EXPLAIN_CLOSE) or hasTestTag(UiTags.EXPLAIN_LEARN_MORE)
    sweep.waitFor(explainSheet)
    sweep.audit("Watch, the uptalk chip's \"What's this?\" sheet")
    sweep.back()
    sweep.waitForNone(explainSheet)

    sweep.open(WatchTags.MODE_PICKER, WatchTags.PICKER_SHEET)
    sweep.audit("Watch, the mode picker")
    sweep.back()
    sweep.waitForNoTag(WatchTags.PICKER_SHEET)

    sweep.activate(onCurrentPage(watch, WatchTags.MORE))
    sweep.waitForTag(WatchTags.MORE_SHEET)
    sweep.audit("Watch, the short's More sheet")
    sweep.open(WatchTags.MORE_MARKS, WatchTags.LEGEND_SHEET)
    sweep.audit("Watch, \"What do the marks mean?\"")
    sweep.back()
    sweep.waitForNoTag(WatchTags.LEGEND_SHEET)

    sweep.activate(onCurrentPage(watch, WatchTags.SHADOW))
    sweep.waitForTag(WatchTags.SHADOW_SHEET)
    sweep.audit("Watch, the Shadow sheet")
    sweep.back()
    sweep.waitForNoTag(WatchTags.SHADOW_SHEET)

    // The end card, after the last short of a fresh feed in order (as the Watch area reaches it).
    phono.resetStacks()
    watch.openInOrder(id)
    watch.dismissCoachMarks()
    val total = watch.total()
    repeat(total - 1) { watch.tapNext() }
    compose.onNodeWithTag(WatchTags.NEXT).performClick()
    sweep.waitForTag(WatchTags.END)
    sweep.audit("Watch, the end card")
    sweep.assertClean()
  }

  @Test
  @Sweeps(LibraryKey::class)
  fun library() {
    start()
    val ids = clips("Ordering coffee", "At the station", "A walk in the park")
    phono.launch()
    show(LibraryKey)
    sweep.waitForTag(LibraryTags.row(ids.first()), SYNC_WAIT_MS)
    sweep.audit("Library, three clips")
    sweep.open(LibraryTags.SORT, LibraryTags.sortOption(ClipSort.entries.first()))
    sweep.audit("Library, the sort menu")
    sweep.back()
    sweep.waitForNoTag(LibraryTags.sortOption(ClipSort.entries.first()))
    compose.onNode(hasTestTag(ClipCardTags.MORE) and hasAnyAncestor(hasTestTag(LibraryTags.row(ids.first()))), useUnmergedTree = true)
      .performClick()
    sweep.waitForTag(LibraryTags.menu(RowMenuItem.WATCH))
    sweep.audit("Library, a row's menu")
    sweep.open(LibraryTags.menu(RowMenuItem.REMOVE_FROM_PHONE), LibraryTags.REMOVE_DIALOG)
    sweep.audit("Library, \"Remove from this phone?\"")
    sweep.assertClean()
  }

  @Test
  @Sweeps(ClipKey::class)
  fun clipPage() {
    start()
    val id = clips("Ordering coffee").single()
    phono.launch()
    show(ClipKey(id))
    sweep.waitForTag(LibraryTags.CLIP_TITLE)
    sweep.waitForTag(LibraryTags.tab(ClipTab.SHORTS))
    sweep.audit("Clip page, Shorts")
    sweep.tap(LibraryTags.tab(ClipTab.SUMMARY))
    sweep.reveal(LibraryTags.ABOUT)
    sweep.audit("Clip page, Summary")
    sweep.open(LibraryTags.REMOVE_FROM_PHONE, LibraryTags.REMOVE_DIALOG)
    sweep.audit("Clip page, \"Remove from this phone?\"")
    sweep.assertClean()
  }

  @Test
  @Sweeps(LessonKey::class)
  fun lesson() {
    start()
    val id = runBlocking { seeder.seedAudioClip(TITLE, RULES_3) }
    phono.launch()
    val lesson = LessonRobot(compose, phono)
    lesson.openFull(id, segment = 0, word = 4)
    lesson.waitForWord("water")
    LessonStep.entries.filterNot(lesson::isOpen).forEach(lesson::tapStep)
    sweep.audit("Word lesson (page), every step open")
    // Step 3's card of flapping: its "What's this?" opens the change's sheet.
    val changeExplain = hasTestTag(UiTags.EXPLAIN_BUTTON) and hasAnyAncestor(hasTestTag(LessonTags.card(FLAPPING)))
    sweep.tapMatching(changeExplain)
    sweep.waitForTag(LessonTags.CHANGE_SHEET)
    sweep.audit("Word lesson, a change's \"What's this?\" sheet")
    sweep.back()
    sweep.waitForNoTag(LessonTags.CHANGE_SHEET)
    // A term's "What's this?" elsewhere in the lesson (Compare's sounds, the facts of step 3).
    val termExplain = hasTestTag(UiTags.EXPLAIN_BUTTON) and !hasAnyAncestor(hasTestTag(LessonTags.card(FLAPPING)))
    sweep.tapMatching(termExplain)
    val explainSheet = hasTestTag(UiTags.EXPLAIN_CLOSE) or hasTestTag(UiTags.EXPLAIN_LEARN_MORE)
    sweep.waitFor(explainSheet)
    sweep.audit("Word lesson, a term's \"What's this?\" sheet")
    sweep.back()
    sweep.waitForNone(explainSheet)

    phono.resetStacks()
    lesson.openOverFeed(id, segment = 0, word = 4)
    lesson.waitForWord("water")
    sweep.audit("Word lesson (sheet over the paused feed)")
    sweep.assertClean()
  }

  @Test
  @Sweeps(PracticeKey::class, SavedKey::class)
  fun practiceAndSaved() {
    start()
    clips("A walk in the park")
    phono.launch()
    val practice = PracticeRobot(compose, phono)
    practice.openTab()
    practice.awaitStart()
    sweep.audit("Practice, the start card")
    practice.start()
    sweep.audit("Practice, a question")
    practice.answer()
    sweep.audit("Practice, an answered question")
    practice.tap(QuestionTags.SAVE)
    val saved = sweep.words(UiR.string.feedback_saved)
    compose.waitUntil(PhonoRobot.TIMEOUT_MS) { practice.text(QuestionTags.SAVE).contains(saved) }
    practice.finishSession()
    sweep.audit("Practice, the results")
    practice.tap(PracticeTags.BACK_TO_START)
    practice.waitForTag(PracticeTags.RESET)
    sweep.audit("Practice, with accuracy")
    sweep.tap(PracticeTags.RESET)
    sweep.waitForTag(PracticeTags.RESET_DIALOG)
    sweep.audit("Practice, \"Reset\" confirmation")
    sweep.back()
    sweep.waitForNoTag(PracticeTags.RESET_DIALOG)

    show(SavedKey)
    sweep.waitForTag(PracticeTags.SAVED_LIST)
    sweep.audit("Saved, a saved word")
    sweep.assertClean()
  }

  @Test
  @Sweeps(StorageKey::class)
  fun storage() {
    start()
    // With its video: "Remove all videos" shows only while a video is on this phone (Download videos is on by default).
    seeder.computer.clips = FixtureClips.synthetic(words = WORDS, phrases = PHRASES)
    val id = runBlocking { seeder.seedLibrary("Ordering coffee", video = true) }.single()
    phono.launch()
    show(StorageKey)
    sweep.waitForTag(SettingsTags.storageClip(id), SYNC_WAIT_MS)
    compose.waitUntil(SYNC_WAIT_MS) {
      seeder.workDriver.runEnqueued(periodic = false)
      runCatching {
        compose.onNodeWithTag(SettingsTags.STORAGE_LIST).performScrollToNode(hasTestTag(SettingsTags.STORAGE_REMOVE_ALL))
      }.isSuccess
    }
    compose.onNodeWithTag(SettingsTags.STORAGE_LIST).performScrollToIndex(0)
    sweep.audit("Storage, a clip and its video on this phone")
    // By their click actions: the rows move while the video's download line updates.
    sweep.activate(hasTestTag(SettingsTags.storageRemove(id)))
    sweep.waitForTag(SettingsTags.REMOVE_DIALOG)
    sweep.audit("Storage, \"Remove from this phone?\"")
    sweep.back()
    sweep.waitForNoTag(SettingsTags.REMOVE_DIALOG)
    sweep.activate(hasTestTag(SettingsTags.STORAGE_REMOVE_ALL))
    sweep.waitForTag(SettingsTags.REMOVE_ALL_DIALOG)
    sweep.audit("Storage, \"Remove all videos?\"")
    sweep.assertClean()
  }

  @Test
  @Sweeps(YourComputerKey::class, ConnectionDetailsKey::class, ConnectKey::class)
  fun yourComputer() {
    start()
    runBlocking { seeder.pair() }
    phono.launch()
    show(YourComputerKey)
    sweep.reveal(SettingsTags.COMPUTER_FORGET)
    sweep.audit("Your computer, paired")
    sweep.tap(SettingsTags.COMPUTER_FORGET)
    sweep.waitForTag(SettingsTags.FORGET_DIALOG)
    sweep.audit("Your computer, \"Forget this computer?\"")
    sweep.back()
    sweep.waitForNoTag(SettingsTags.FORGET_DIALOG)

    phono.resetStacks()
    show(ConnectionDetailsKey)
    sweep.reveal(ConnectTags.DETAILS_FACTS)
    sweep.audit("Connection details, paired")

    listOf(ConnectMode.CONNECT_AGAIN, ConnectMode.NEW_ADDRESS).forEach { mode ->
      phono.resetStacks()
      show(ConnectKey(mode))
      val found = sweep.awaitConnectSearch(mode)
      sweep.audit("Connect to your computer ($mode), paired, $found")
    }
    sweep.assertClean()
  }

  @Test
  @Sweeps(RequestsKey::class, RequestDetailKey::class)
  fun requestsOnTheComputer() {
    start()
    runBlocking { seeder.pair() }
    phono.launch()
    val requests = RequestsRobot(compose, phono, queue)
    requests.openAddClip()
    requests.type(LINK)
    requests.submit()
    // The computer holds the job in line (the fake never starts one by itself), so the request offers "Cancel".
    val sent = requests.awaitQueue(drive = { seeder.workDriver.runEnqueued() }) { queue ->
      queue.singleOrNull()?.let { it.jobId != null && RequestAction.CANCEL in it.actions } == true
    }.single()
    phono.resetStacks()
    show(RequestsKey)
    sweep.waitForTag(RequestsTags.request(sent.id))
    sweep.audit("Requests, a link on the computer")
    show(RequestDetailKey(sent.id))
    sweep.waitForTag(RequestsTags.DETAIL_CARD)
    sweep.audit("Request detail, a link on the computer")
    requests.tapInDetail(RequestAction.CANCEL)
    sweep.waitForTag(RequestsTags.CANCEL_DIALOG)
    sweep.audit("Request detail, \"Cancel this request?\"")
    sweep.assertClean()
  }

  /**
   * Connect's pairing states (spec F-02) against the fake computer: no computer answered, a typed address found, a code
   * that did not match, and connected.
   */
  @Test
  @Sweeps(ConnectKey::class)
  fun pairing() {
    start()
    phono.launch()
    val connect = ConnectRobot(compose, phono)
    val computer = seeder.computer
    discovery.computerAnswers = false
    show(ConnectKey(ConnectMode.FROM_HOME))
    connect.waitForWords(ConnectTags.NOTHING_FOUND, sweep.words(ConnectR.string.connect_none_title), timeoutMs = ConnectRobot.SEARCH_TIMEOUT_MS)
    sweep.audit("Connect, no computer answered")

    connect.checkAddress(computer.address)
    connect.waitForWords(ConnectTags.ADDRESS_RESULT, sweep.words(ConnectR.string.connect_address_found, computer.name))
    sweep.audit("Connect, a typed address found")

    val code = computer.newPairingCode()
    val wrong = ((code.toInt() + 1) % CODE_SPACE).toString().padStart(CODE_LENGTH, '0')
    connect.enterCodeAndConnect(wrong)
    connect.waitForWords(ConnectTags.CODE_ERROR, sweep.words(ConnectR.string.connect_error_invalid))
    sweep.audit("Connect, a code that did not match")

    connect.enterCodeAndConnect(computer.newPairingCode())
    connect.waitForSuccess()
    sweep.audit("Connect, connected")
    sweep.assertClean()
  }

  /** The shell's "Connect again" banner (design 9.23), once the computer has revoked this phone. */
  @Test
  fun theConnectAgainBanner() {
    start()
    runBlocking { seeder.pair() }
    phono.launch()
    seeder.computer.revokeDevice()
    compose.waitUntil(SYNC_WAIT_MS) {
      runBlocking { sync.syncNow(SyncReason.SYNC_NOW) }
      seeder.workDriver.runEnqueued(periodic = false)
      sweep.has(ShellTags.BANNER)
    }
    sweep.audit("Home, under the \"Connect again\" banner")
    sweep.assertClean()
  }

  /**
   * Audits each coach mark of a first visit (spec F-01 item 4, one at a time; at least one shows on a fresh install),
   * then dismisses it ("Got it") and waits for the next one, whose words differ, or for none.
   */
  private fun auditEachCoachMark() {
    sweep.waitForTag(UiTags.COACH_GOT_IT)
    var mark = 0
    while (sweep.has(UiTags.COACH_GOT_IT)) {
      check(++mark <= MAX_COACH_MARKS) { "a coach mark is still on screen after $MAX_COACH_MARKS were dismissed" }
      val words = coachWords()
      sweep.audit("Watch, coach mark $mark ($words)")
      // By its click action (TalkBack's double-tap): the mark is the captions' footer, so on a short whose slip and
      // captions fill the card it waits below their fold, and a touch would need the captions scrolled to it first.
      compose.onNodeWithTag(UiTags.COACH_GOT_IT, useUnmergedTree = true).performSemanticsAction(SemanticsActions.OnClick)
      compose.waitUntil(PhonoRobot.TIMEOUT_MS) { coachWords() != words }
    }
  }

  /** The words of the coach mark on screen, or null when none shows. */
  private fun coachWords(): String? =
    compose.onAllNodes(hasAnyAncestor(hasTestTag(WatchTags.COACH)), useUnmergedTree = true)
      .fetchSemanticsNodes(atLeastOneRootRequired = false)
      .flatMap { it.config.getOrNull(SemanticsProperties.Text).orEmpty() }
      .joinToString(" ") { it.text }
      .ifEmpty { null }

  /**
   * Every finished job serves WP-12's synthetic clip with each phrase's intonation judged uptalk (a statement that rises
   * where it usually falls), so the captions of every short end with the uptalk chip and its "What's this?".
   */
  private fun withUptalk(words: Int, phrases: Int): ClipContentProvider {
    val analysis = AnalysisFixtures.synthetic(words, phrases)
    val segments = (analysis.getValue("segments") as JsonArray).map { segment ->
      segment as JsonObject
      val units = (segment.getValue("intonation_units") as JsonArray).map { unit ->
        JsonObject(
          unit as JsonObject + mapOf(
            "type" to JsonPrimitive("statement"),
            "final_contour" to JsonPrimitive("rising"),
            "expected_contour" to JsonPrimitive("falling"),
            "matches_expected" to JsonPrimitive(false),
            "uptalk" to JsonPrimitive(true),
          ),
        )
      }
      JsonObject(segment + ("intonation_units" to JsonArray(units)))
    }
    val edited = JsonObject(analysis + ("segments" to JsonArray(segments)))
    return ClipContentProvider { _, separateDialogue -> FixtureClips.content(edited, separateDialogue) }
  }

  /** [tag] on the page of the short on screen (the pager keeps its neighbours composed). */
  private fun onCurrentPage(watch: WatchRobot, tag: String): SemanticsMatcher =
    hasTestTag(tag) and hasAnyAncestor(hasTestTag(WatchTags.page(watch.current() - 1)))

  private companion object {
    const val LIMIT_S = 300L
    const val WORDS = 300
    const val PHRASES = 60
    const val SYNC_WAIT_MS = 30_000L

    /** More pages than a set has shorts (8 at most, spec F-08). */
    const val SET_GUARD = 12

    /** More than the feed's four coach marks (swipe, tap a word, hold for slow, the marks). */
    const val MAX_COACH_MARKS = 8
    const val TITLE = "Two friends at the lake"
    const val LINK = "https://youtu.be/e2eA11yComputer"

    /** The change of "water" in [RULES_3] (the label key of `ChangeLabel`). */
    const val FLAPPING = "flapping"

    /** Pairing codes are six digits (spec F-02). */
    const val CODE_LENGTH = 6
    const val CODE_SPACE = 1_000_000

    /** WP-12's rules-3 clip data: palatalization across a boundary, flapping, a contraction, a low-confidence word. */
    val RULES_3 = FixtureClips.of(AnalysisFixtures.Variant.RULES_3)
  }
}
