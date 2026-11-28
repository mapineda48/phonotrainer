package com.mapineda48.phonotrainer.e2e.a11y

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.navigation3.runtime.NavKey
import androidx.test.platform.app.InstrumentationRegistry
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.api.Notifier
import com.mapineda48.phonotrainer.core.domain.api.RequestRepository
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.domain.model.ChangeLabel
import com.mapineda48.phonotrainer.core.domain.model.EndOfShort
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.NotificationPermission
import com.mapineda48.phonotrainer.core.domain.model.RequestAction
import com.mapineda48.phonotrainer.core.domain.model.RequestId
import com.mapineda48.phonotrainer.core.navigation.AboutKey
import com.mapineda48.phonotrainer.core.navigation.AddClipKey
import com.mapineda48.phonotrainer.core.navigation.AddClipStart
import com.mapineda48.phonotrainer.core.navigation.ClipKey
import com.mapineda48.phonotrainer.core.navigation.ConnectKey
import com.mapineda48.phonotrainer.core.navigation.ConnectMode
import com.mapineda48.phonotrainer.core.navigation.ConnectionDetailsKey
import com.mapineda48.phonotrainer.core.navigation.GlossaryIndexKey
import com.mapineda48.phonotrainer.core.navigation.HelpKey
import com.mapineda48.phonotrainer.core.navigation.HomeKey
import com.mapineda48.phonotrainer.core.navigation.InsightsKey
import com.mapineda48.phonotrainer.core.navigation.InternalEntry
import com.mapineda48.phonotrainer.core.navigation.IpaChartKey
import com.mapineda48.phonotrainer.core.navigation.LearnKey
import com.mapineda48.phonotrainer.core.navigation.LessonKey
import com.mapineda48.phonotrainer.core.navigation.LessonOrigin
import com.mapineda48.phonotrainer.core.navigation.LessonPresentation
import com.mapineda48.phonotrainer.core.navigation.LibraryKey
import com.mapineda48.phonotrainer.core.navigation.LicencesKey
import com.mapineda48.phonotrainer.core.navigation.NavTarget
import com.mapineda48.phonotrainer.core.navigation.NotificationSettingsKey
import com.mapineda48.phonotrainer.core.navigation.PhenomenonKey
import com.mapineda48.phonotrainer.core.navigation.PhraseDetailsKey
import com.mapineda48.phonotrainer.core.navigation.PracticeKey
import com.mapineda48.phonotrainer.core.navigation.RequestDetailKey
import com.mapineda48.phonotrainer.core.navigation.RequestsKey
import com.mapineda48.phonotrainer.core.navigation.SavedKey
import com.mapineda48.phonotrainer.core.navigation.SettingsKey
import com.mapineda48.phonotrainer.core.navigation.StorageKey
import com.mapineda48.phonotrainer.core.navigation.Tab
import com.mapineda48.phonotrainer.core.navigation.WatchKey
import com.mapineda48.phonotrainer.core.navigation.WelcomeKey
import com.mapineda48.phonotrainer.core.navigation.YourComputerKey
import com.mapineda48.phonotrainer.core.ui.UiTags
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.requests.RequestsRobot
import com.mapineda48.phonotrainer.e2e.share.ShareRobot
import com.mapineda48.phonotrainer.e2e.support.TestNotifications
import com.mapineda48.phonotrainer.feature.connect.ConnectTags
import com.mapineda48.phonotrainer.feature.home.HomeTags
import com.mapineda48.phonotrainer.feature.learn.LearnTags
import com.mapineda48.phonotrainer.feature.lesson.LessonTags
import com.mapineda48.phonotrainer.feature.library.LibraryTags
import com.mapineda48.phonotrainer.feature.onboarding.OnboardingTags
import com.mapineda48.phonotrainer.feature.practice.PracticeTags
import com.mapineda48.phonotrainer.feature.requests.R as RequestsR
import com.mapineda48.phonotrainer.feature.requests.RequestsTags
import com.mapineda48.phonotrainer.feature.settings.SettingsTags
import com.mapineda48.phonotrainer.feature.share.R as ShareR
import com.mapineda48.phonotrainer.feature.share.ShareTags
import com.mapineda48.phonotrainer.feature.watch.WatchTags
import com.mapineda48.phonotrainer.shell.ShellTags
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import java.util.concurrent.TimeUnit
import javax.inject.Inject
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.Timeout

/**
 * The accessibility sweep (work-plan WP-19, SC-12 automated) on a phone that never paired: every destination, tab,
 * dialog and sheet a learner reaches without a computer, through the real shell and the real repositories, each
 * audited by `A11yAudit`'s scrolling audit (a label on every clickable node, a role, touch targets of 48 × 48 dp, and
 * no control left out of view). One test per destination; a failure names the state ("Settings, the Mix sheet"). The
 * share sheet is audited in each of its phases and dialogs a phone reaches alone, and the notification question in
 * its two places (each test starts with notifications never allowed, whichever area allowed them before). Every state
 * a test names is waited for, never audited only if it happens to show. The states that need a computer are
 * [SeededSweepTest]'s.
 */
@OptIn(ExperimentalTestApi::class)
@HiltAndroidTest
class UnpairedSweepTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  /** A stuck test gives the one managed device of this computer back (work-plan 1.2). */
  @get:Rule(order = 2)
  val timeout: Timeout = Timeout.builder().withTimeout(LIMIT_S, TimeUnit.SECONDS).withLookingForStuckThread(true).build()

  @Inject lateinit var settings: SettingsRepository

  @Inject lateinit var queue: RequestRepository

  @Inject lateinit var notifier: Notifier

  private val phono = PhonoRobot(compose)
  private val sweep = SweepRobot(compose, phono)
  private var share: ShareRobot? = null

  /**
   * The settings of the test, then the app. The notification question (F-23) is asked after the first request only
   * while it was never answered; [notificationsAsked] true keeps it away from a flow that audits other states (the
   * questions have their own tests, [addAClipsNotificationQuestion] and [theShareSheetsNotificationQuestion]).
   */
  private fun start(welcomeDone: Boolean = true, notificationsAsked: Boolean = false, launch: Boolean = true) {
    hilt.inject()
    runBlocking { settings.update { it.copy(welcomeDone = welcomeDone, notificationsAsked = notificationsAsked) } }
    if (launch) phono.launch()
  }

  /**
   * Fails, saying why, unless the notification question will be asked: notifications never allowed nor asked about,
   * as every test starts (`PerTestIsolation` takes back the grant of another area of the same run), so the question's
   * audits never depend on which classes ran before.
   */
  private fun assertTheQuestionIsAsked() {
    TestNotifications.assertNeverAllowed(InstrumentationRegistry.getInstrumentation().targetContext)
    assertWithMessage("notifications read ${notifier.permissionState.value}, so the question would not be asked")
      .that(notifier.permissionState.value).isEqualTo(NotificationPermission.NOT_ASKED)
  }

  /** Opens [key] on the current tab's stack and waits until the shell shows it. */
  private fun show(key: NavKey) {
    phono.open(key)
    phono.assertShown(key)
  }

  @After
  fun tearDown() {
    share?.let {
      it.finishSheets()
      it.finishSharingApp()
    }
    if (phono.isLaunched()) phono.scenario.close()
  }

  @Test
  @Sweeps(HomeKey::class)
  fun home() {
    start()
    sweep.waitForTag(HomeTags.PAGE)
    sweep.waitForTag(HomeTags.block("teaching"))
    sweep.audit("Home, first run")
    sweep.assertClean()
  }

  @Test
  @Sweeps(WatchKey::class)
  fun watch() {
    start()
    phono.tab(Tab.WATCH)
    sweep.waitForTag(WatchTags.EMPTY)
    sweep.audit("Watch, nothing on this phone")
    sweep.assertClean()
  }

  @Test
  @Sweeps(LearnKey::class)
  fun learn() {
    start()
    phono.tab(Tab.LEARN)
    sweep.waitForTag(LearnTags.LIST)
    sweep.audit("Learn")
    sweep.assertClean()
  }

  @Test
  @Sweeps(PracticeKey::class)
  fun practice() {
    start()
    phono.tab(Tab.PRACTICE)
    sweep.waitForTag(PracticeTags.EMPTY)
    sweep.audit("Practice, nothing to practice")
    show(PracticeKey(focus = "flapping"))
    sweep.waitForTag(PracticeTags.SCREEN)
    sweep.audit("Practice focused on flapping, nothing to practice")
    sweep.assertClean()
  }

  @Test
  @Sweeps(LibraryKey::class)
  fun library() {
    start()
    show(LibraryKey)
    sweep.waitForTag(LibraryTags.EMPTY)
    sweep.audit("Library, first run")
    sweep.assertClean()
  }

  @Test
  @Sweeps(ClipKey::class)
  fun clipPage() {
    start()
    show(ClipKey(JobId("e2e-a11y-not-on-this-phone")))
    sweep.waitForTag(LibraryTags.CLIP_GONE)
    sweep.audit("Clip page, a clip this phone does not have")
    sweep.assertClean()
  }

  @Test
  @Sweeps(RequestsKey::class, RequestDetailKey::class, AddClipKey::class)
  fun requestsAndAddAClip() {
    start(notificationsAsked = true)
    val requests = RequestsRobot(compose, phono, queue)
    show(RequestsKey)
    sweep.waitForTag(RequestsTags.EMPTY)
    sweep.audit("Requests, nothing in progress")

    show(RequestDetailKey(RequestId("e2e-a11y-unknown")))
    sweep.waitForTag(RequestsTags.DETAIL_REMOVED)
    sweep.audit("Request detail, a request this phone does not have")

    show(AddClipKey(AddClipStart.PASTE))
    sweep.waitForTag(RequestsTags.ADD_LINK)
    sweep.audit("Add a clip, from Paste")
    phono.resetStacks()
    show(AddClipKey())
    sweep.waitForTag(RequestsTags.ADD_LINK)
    sweep.audit("Add a clip")
    requests.type(LINK)
    sweep.waitForTag(RequestsTags.ADD_SITE)
    sweep.audit("Add a clip, with a link")
    requests.submit()
    // Answered before (start): no question; it has its own test.
    sweep.waitForTag(RequestsTags.ADD_DONE)
    sweep.audit("Add a clip, added")

    // The link waits on this phone: Requests, its detail and the removal confirmation.
    val waiting = requests.awaitQueue { it.size == 1 }.single()
    phono.resetStacks()
    show(RequestsKey)
    sweep.waitForTag(RequestsTags.request(waiting.id))
    sweep.audit("Requests, a link waiting on this phone")
    show(RequestDetailKey(waiting.id))
    sweep.waitForTag(RequestsTags.DETAIL_CARD)
    sweep.audit("Request detail, a link waiting on this phone")
    requests.tapInDetail(RequestAction.REMOVE)
    sweep.waitForTag(RequestsTags.REMOVE_DIALOG)
    sweep.audit("Request detail, the removal confirmation")
    sweep.assertClean()
  }

  /** Add a clip's notification question (F-23), after the first request of a phone that was never asked. */
  @Test
  fun addAClipsNotificationQuestion() {
    start()
    assertTheQuestionIsAsked()
    val requests = RequestsRobot(compose, phono, queue)
    requests.openAddClip()
    requests.type(LINK)
    requests.submit()
    sweep.waitFor(hasText(sweep.words(RequestsR.string.add_notify_title)))
    sweep.audit("Add a clip, the notification question")
    sweep.assertClean()
  }

  @Test
  @Sweeps(ConnectKey::class)
  fun connect() {
    start()
    ConnectMode.entries.forEach { mode ->
      show(ConnectKey(mode))
      val found = sweep.awaitConnectSearch(mode)
      sweep.audit("Connect to your computer ($mode), $found")
      phono.resetStacks()
    }
    sweep.assertClean()
  }

  @Test
  @Sweeps(ConnectionDetailsKey::class)
  fun connectionDetails() {
    start()
    show(ConnectionDetailsKey)
    sweep.waitForTag(ConnectTags.DETAILS)
    sweep.audit("Connection details, not paired")
    sweep.assertClean()
  }

  @Test
  @Sweeps(PhenomenonKey::class)
  fun phenomenon() {
    start()
    show(PhenomenonKey(ChangeLabel("flapping")))
    sweep.waitForTag(LearnTags.PHENOMENON_LIST)
    sweep.audit("Flapping")
    sweep.open(LearnTags.PHENOMENON_EXPLAIN, LearnTags.CHANGE_SHEET)
    sweep.audit("Flapping, its \"What's this?\" sheet")
    sweep.back()
    sweep.waitForNoTag(LearnTags.CHANGE_SHEET)
    // "Can you copy it?", far down the list: the register's "What's this?".
    sweep.tap(LearnTags.PHENOMENON_REGISTER_EXPLAIN)
    sweep.waitFor(hasTestTag(UiTags.EXPLAIN_CLOSE) or hasTestTag(UiTags.EXPLAIN_LEARN_MORE))
    sweep.audit("Flapping, the register's \"What's this?\" sheet")
    sweep.back()
    phono.resetStacks()
    show(PhenomenonKey(ChangeLabel("e2e-a11y-no-such-change")))
    sweep.waitForTag(LearnTags.PHENOMENON_UNKNOWN)
    sweep.audit("A change page for a change PhonoTrainer does not know")
    sweep.assertClean()
  }

  @Test
  @Sweeps(IpaChartKey::class)
  fun ipaChart() {
    start()
    show(IpaChartKey())
    sweep.waitForTag(LearnTags.IPA_LIST)
    sweep.audit("IPA chart")
    tapFirst(prefix = LearnTags.symbol(""))
    sweep.waitForTag(LearnTags.IPA_SHEET)
    sweep.audit("IPA chart, a symbol's sheet")
    sweep.assertClean()
  }

  @Test
  @Sweeps(InsightsKey::class)
  fun insights() {
    start()
    show(InsightsKey)
    sweep.waitForTag(UiTags.STUB_TITLE)
    sweep.audit("Insights (v1-core stub)")
    sweep.assertClean()
  }

  @Test
  @Sweeps(SavedKey::class)
  fun saved() {
    start()
    phono.tab(Tab.PRACTICE)
    show(SavedKey)
    sweep.waitForTag(PracticeTags.SAVED_EMPTY)
    sweep.audit("Saved, nothing saved")
    sweep.assertClean()
  }

  @Test
  @Sweeps(SettingsKey::class)
  fun settings() {
    start()
    show(SettingsKey)
    sweep.waitForTag(SettingsTags.PAGE)
    sweep.audit("Settings")
    sweep.open(SettingsTags.END_OF_SHORT, SettingsTags.endOfShort(EndOfShort.entries.first()))
    sweep.audit("Settings, the \"At the end of a short\" menu")
    // The audit's walk can close the menu itself (its popup goes when the page under it scrolls): Back only while the
    // menu shows, or it would leave Settings.
    val firstChoice = SettingsTags.endOfShort(EndOfShort.entries.first())
    if (sweep.has(firstChoice)) sweep.back()
    sweep.waitForNoTag(firstChoice)
    sweep.waitForTag(SettingsTags.PAGE)
    sweep.open(SettingsTags.MIX, SettingsTags.MIX_SHEET)
    sweep.audit("Settings, the Mix sheet")
    sweep.assertClean()
  }

  @Test
  @Sweeps(StorageKey::class)
  fun storage() {
    start()
    show(StorageKey)
    sweep.waitForTag(SettingsTags.STORAGE_LIST)
    sweep.audit("Storage, nothing on this phone")
    sweep.assertClean()
  }

  @Test
  @Sweeps(YourComputerKey::class)
  fun yourComputer() {
    start()
    show(YourComputerKey)
    sweep.waitForTag(SettingsTags.COMPUTER_NONE)
    sweep.audit("Your computer, none")
    sweep.assertClean()
  }

  @Test
  @Sweeps(NotificationSettingsKey::class)
  fun notifications() {
    start()
    show(NotificationSettingsKey)
    sweep.waitForTag(SettingsTags.NOTIFY_LIST)
    sweep.audit("Notifications")
    sweep.assertClean()
  }

  @Test
  @Sweeps(AboutKey::class)
  fun about() {
    start()
    show(AboutKey)
    sweep.waitForTag(SettingsTags.ABOUT_LIST)
    sweep.audit("About")
    sweep.tap(SettingsTags.ABOUT_READ_LICENCE)
    sweep.waitForTag(SettingsTags.LICENCE_SHEET)
    sweep.audit("About, the app's licence")
    sweep.assertClean()
  }

  @Test
  @Sweeps(LicencesKey::class)
  fun licences() {
    start()
    show(LicencesKey)
    sweep.waitForTag(SettingsTags.LICENCES_LIST, LICENCES_WAIT_MS)
    sweep.audit("Open-source licences")
    tapFirst(prefix = SettingsTags.licence(""))
    sweep.waitForTag(SettingsTags.LICENCE_SHEET)
    sweep.audit("Open-source licences, a licence's text")
    sweep.assertClean()
  }

  @Test
  @Sweeps(HelpKey::class)
  fun help() {
    start()
    show(HelpKey)
    sweep.waitForTag(SettingsTags.HELP_LIST)
    sweep.audit("Help")
    sweep.open(SettingsTags.HELP_MARKS, SettingsTags.HELP_LEGEND)
    sweep.audit("Help, \"What do the marks mean?\"")
    sweep.assertClean()
  }

  @Test
  @Sweeps(WelcomeKey::class)
  fun welcome() {
    start(welcomeDone = false)
    phono.assertShown(WelcomeKey())
    sweep.waitForTag(OnboardingTags.WELCOME)
    var page = 1
    sweep.audit("Welcome, page $page")
    while (sweep.has(OnboardingTags.NEXT)) {
      val before = titleOf()
      sweep.tap(OnboardingTags.NEXT)
      compose.waitUntil(PhonoRobot.TIMEOUT_MS) { titleOf() != before }
      page++
      sweep.audit("Welcome, page $page")
    }
    sweep.assertClean()
  }

  @Test
  @Sweeps(GlossaryIndexKey::class)
  fun wordsWeUse() {
    start()
    show(GlossaryIndexKey)
    sweep.waitForTag(LearnTags.GLOSSARY_LIST)
    sweep.audit("Words we use")
    tapFirst(prefix = LearnTags.glossaryRow(""))
    sweep.waitFor(hasTestTag(UiTags.EXPLAIN_CLOSE) or hasTestTag(UiTags.EXPLAIN_LEARN_MORE))
    sweep.audit("Words we use, a term's \"What's this?\" sheet")
    sweep.back()
    val field = hasSetTextAction() and hasAnyAncestor(hasTestTag(LearnTags.GLOSSARY_SEARCH))
    sweep.waitFor(field)
    compose.onNode(field, useUnmergedTree = true).performTextReplacement("zzqx")
    sweep.waitForTag(LearnTags.GLOSSARY_NO_MATCH)
    sweep.audit("Words we use, no term matches")
    sweep.assertClean()
  }

  @Test
  @Sweeps(LessonKey::class)
  fun lessonOfAClipNotOnThisPhone() {
    start()
    val gone = JobId("e2e-a11y-not-on-this-phone")
    show(LessonKey(gone, 0, 0, LessonOrigin.SAVED, LessonPresentation.FULL))
    sweep.waitForTag(LessonTags.UNAVAILABLE)
    sweep.audit("Word lesson (page), its clip is not on this phone")
    phono.resetStacks()
    phono.tab(Tab.WATCH)
    show(LessonKey(gone, 0, 0, LessonOrigin.FEED, LessonPresentation.SHEET))
    sweep.waitForTag(LessonTags.UNAVAILABLE)
    sweep.audit("Word lesson (sheet over the feed), its clip is not on this phone")
    sweep.assertClean()
  }

  @Test
  @Sweeps(PhraseDetailsKey::class)
  fun phraseDetails() {
    start()
    phono.tab(Tab.WATCH)
    show(PhraseDetailsKey(JobId("e2e-a11y-not-on-this-phone"), 0))
    sweep.waitForTag(UiTags.STUB_TITLE)
    sweep.audit("Phrase details (v1-core stub)")
    sweep.assertClean()
  }

  /** The shell's one notice (a snackbar with "Dismiss"), as a notification for a request the phone no longer has posts it. */
  @Test
  fun theShellsNotice() {
    start()
    val context = InstrumentationRegistry.getInstrumentation().targetContext
    phono.deliver(InternalEntry.intent(context, NavTarget.RequestDetail(RequestId("e2e-a11y-gone"))))
    phono.assertShown(RequestsKey)
    sweep.waitForTag(ShellTags.SNACKBAR)
    sweep.audit("The shell's notice over Requests")
    sweep.assertClean()
  }

  /**
   * The share confirmation sheet (`ShareActivity`, design 9.22) over another app, not paired: a shared link, then what
   * it says of text with no link and of a file type the computer cannot analyze.
   */
  @Test
  fun theShareSheet() {
    val robot = startSharing()
    robot.shareText("A scene to study $LINK")
    robot.awaitTag(ShareTags.PRIMARY)
    sweep.audit("Share sheet, a link while not paired")
    robot.tap(ShareTags.CANCEL)
    robot.awaitClosed()

    robot.shareText("What a great scene!")
    robot.awaitText(sweep.words(ShareR.string.share_no_link))
    sweep.audit("Share sheet, text with no link")
    robot.tap(ShareTags.CLOSE)
    robot.awaitClosed()

    robot.shareFiles(listOf(robot.amrItem()), type = "audio/amr")
    robot.awaitText(sweep.words(ShareR.string.share_unsupported))
    sweep.audit("Share sheet, a file type the computer cannot analyze")
    sweep.assertClean()
  }

  /** The share sheet while a shared file is copied to the phone (spec 8.4), and Back's "Stop adding this video?". */
  @Test
  fun theShareSheetWhileAFileIsPrepared() {
    val robot = startSharing()
    // A file the sharing app streams slowly, as a cloud file comes: the copy lasts far longer than the audits.
    robot.shareFiles(listOf(robot.slowItem(bytes = SLOW_BYTES, pauseMs = SLOW_PAUSE_MS)))
    robot.addToQueue()
    robot.awaitTag(ShareTags.PREPARING)
    sweep.audit("Share sheet, a file being added")
    robot.back()
    robot.awaitText(sweep.words(ShareR.string.share_stop_title_video))
    sweep.audit("Share sheet, \"Stop adding this video?\"")
    // "Stop": the copy ends and nothing is left behind.
    robot.tapText(sweep.words(ShareR.string.share_stop))
    robot.awaitClosed()
    robot.awaitRequests { it.isEmpty() }
    sweep.assertClean()
  }

  /**
   * The share sheet once a link is added (spec 8.4 item 8). It closes by itself 2 s later, but never with TalkBack on
   * (A-11): touch exploration, what TalkBack turns on, holds it for the audit.
   */
  @Test
  fun theShareSheetOnceALinkIsAdded() {
    val robot = startSharing()
    assumeTrue("this device does not let the test turn touch exploration on", robot.touchExploration(true))
    try {
      robot.shareText("A scene to study $LINK")
      robot.addToQueue()
      robot.awaitTag(ShareTags.DONE)
      sweep.audit("Share sheet, a link added (with TalkBack)")
      sweep.assertClean()
    } finally {
      robot.touchExploration(false)
    }
  }

  /** The share sheet's notification question (F-23), after the first stored request of a phone that was never asked. */
  @Test
  fun theShareSheetsNotificationQuestion() {
    val robot = startSharing(notificationsAsked = false)
    assertTheQuestionIsAsked()
    robot.shareText("A scene to study $LINK")
    robot.addToQueue()
    robot.awaitText(sweep.words(ShareR.string.share_notify_title))
    sweep.audit("Share sheet, the notification question")
    sweep.assertClean()
  }

  /** The settings of a share test (the app itself is not opened: another app shares with it), and the share robot. */
  private fun startSharing(notificationsAsked: Boolean = true): ShareRobot {
    start(notificationsAsked = notificationsAsked, launch = false)
    return ShareRobot(compose, queue).also { share = it }
  }

  /** Taps the first node whose test tag starts with [prefix] (a row of a list whose keys come from content). */
  private fun tapFirst(prefix: String) {
    val matcher = SemanticsMatcher("tagged $prefix…") {
      it.config.getOrNull(SemanticsProperties.TestTag)?.startsWith(prefix) == true
    }
    sweep.waitFor(matcher)
    val node = compose.onAllNodes(matcher, useUnmergedTree = true).onFirst()
    runCatching { node.performScrollTo() }
    node.performClick()
    compose.waitForIdle()
  }

  /** The words of the page's heading (one merged node: the kicker "1 of 3" and the title). */
  private fun titleOf(): String? = compose.onAllNodes(hasTestTag(OnboardingTags.PAGE_TITLE))
    .fetchSemanticsNodes().firstOrNull()?.let { node ->
      node.config.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text }
        ?: node.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")
    }

  private companion object {
    const val LIMIT_S = 240L
    const val LINK = "https://youtu.be/e2eA11ySweep"
    const val LICENCES_WAIT_MS = 20_000L

    /** 16 MB in 32 KB chunks every 100 ms: about 50 s of copying, cut short by "Stop". */
    const val SLOW_BYTES = 16L * 1024 * 1024
    const val SLOW_PAUSE_MS = 100L
  }
}
