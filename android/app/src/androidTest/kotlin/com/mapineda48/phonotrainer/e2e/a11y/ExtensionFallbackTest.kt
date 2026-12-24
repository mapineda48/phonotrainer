package com.mapineda48.phonotrainer.e2e.a11y

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.v2.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.platform.app.InstrumentationRegistry
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.api.SettingsRepository
import com.mapineda48.phonotrainer.core.domain.model.ChangeLabel
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.navigation.ClipKey
import com.mapineda48.phonotrainer.core.navigation.ClipTab
import com.mapineda48.phonotrainer.core.navigation.IpaChartKey
import com.mapineda48.phonotrainer.core.navigation.PhenomenonKey
import com.mapineda48.phonotrainer.core.navigation.Tab
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoSizes
import com.mapineda48.phonotrainer.core.testing.fixtures.AnalysisFixtures
import com.mapineda48.phonotrainer.core.ui.extension.ClipReductionMeters
import com.mapineda48.phonotrainer.core.ui.extension.ClipTranscriptTab
import com.mapineda48.phonotrainer.core.ui.extension.InsightsAvailability
import com.mapineda48.phonotrainer.core.ui.extension.MouthRenderer
import com.mapineda48.phonotrainer.core.ui.extension.PhraseDetailsEntry
import com.mapineda48.phonotrainer.core.ui.extension.RecordSection
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.lesson.LessonRobot
import com.mapineda48.phonotrainer.e2e.support.TestSeeder
import com.mapineda48.phonotrainer.e2e.watch.WatchRobot
import com.mapineda48.phonotrainer.feature.home.HomeTags
import com.mapineda48.phonotrainer.feature.learn.LearnTags
import com.mapineda48.phonotrainer.feature.lesson.LessonStep
import com.mapineda48.phonotrainer.feature.lesson.LessonTags
import com.mapineda48.phonotrainer.feature.library.LibraryTags
import com.mapineda48.phonotrainer.feature.watch.WatchTags
import dagger.hilt.android.testing.HiltAndroidRule
import dagger.hilt.android.testing.HiltAndroidTest
import java.util.Optional
import java.util.concurrent.TimeUnit
import javax.inject.Inject
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.Timeout

/**
 * The v1-core fallback of every extension point of work-plan 4.4, one test per slot, on the managed device through the
 * real shell: no v1-core module binds one (delivery review D-12), so each slot shows what the plan says it shows
 * without it. Mouth: each sound's name and what the mouth does (lesson step 4, Learn's mouth demo, the IPA symbol
 * sheet), no drawing. Record: shadowing only, no "Record" section or menu item. Phrase details: no menu item.
 * Transcript: the Clip page has Shorts and Summary only. Insights: no Home card, no Learn entry. Reduction meters: the
 * Summary goes from its last change row straight to "About this clip", by its tags and by where its rows are drawn.
 */
@OptIn(ExperimentalTestApi::class)
@HiltAndroidTest
class ExtensionFallbackTest {
  @get:Rule(order = 0)
  val hilt = HiltAndroidRule(this)

  @get:Rule(order = 1)
  val compose = createEmptyComposeRule()

  /** A stuck test gives the one managed device of this computer back (work-plan 1.2). */
  @get:Rule(order = 2)
  val timeout: Timeout = Timeout.builder().withTimeout(LIMIT_S, TimeUnit.SECONDS).withLookingForStuckThread(true).build()

  @Inject lateinit var settings: SettingsRepository

  @Inject lateinit var seeder: TestSeeder

  @Inject lateinit var mouth: Optional<MouthRenderer>

  @Inject lateinit var record: Optional<RecordSection>

  @Inject lateinit var phrase: Optional<PhraseDetailsEntry>

  @Inject lateinit var transcript: Optional<ClipTranscriptTab>

  @Inject lateinit var insights: Optional<InsightsAvailability>

  @Inject lateinit var meters: Optional<ClipReductionMeters>

  private val phono = PhonoRobot(compose)
  private val sweep = SweepRobot(compose, phono)
  private val density = InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density

  @Before
  fun setUp() {
    hilt.inject()
    runBlocking { settings.update { it.copy(welcomeDone = true) } }
  }

  @After
  fun tearDown() {
    if (phono.isLaunched()) phono.scenario.close()
  }

  @Test
  fun withoutAMouthRendererEachSoundIsNamedWithWhatTheMouthDoesAndNothingIsDrawn() {
    assertThat(mouth.isPresent).isFalse()
    val id = runBlocking { seeder.seedAudioClip(TITLE, RULES_3) }
    phono.launch()

    // Lesson step 4 on "water" (flapping): a named sound per button, with what the mouth does; no drawing.
    val lesson = LessonRobot(compose, phono)
    lesson.openFull(id, segment = 0, word = 4)
    lesson.waitForWord("water")
    if (!lesson.isOpen(LessonStep.SEE)) lesson.tapStep(LessonStep.SEE)
    sweep.reveal(LessonTags.mouthSound(0))
    val sounds = wordsOfEach(prefix = tagPrefix(LessonTags.mouthSound(0)))
    assertThat(sounds).isNotEmpty()
    // "[ɾ] voiced alveolar tap" and a sentence: the bracketed symbol, then words that name it and say what it does.
    sounds.forEach { sound ->
      assertWithMessage("a sound button of step 4 shows its symbol in brackets").that(sound).contains("]")
      assertWithMessage("\"$sound\" says more than the bracketed symbol").that(sound.substringAfter("]").trim()).isNotEmpty()
    }
    assertThat(sweep.has(LessonTags.MOUTH_DRAWING)).isFalse()
    assertThat(sweep.has(LessonTags.MOUTH_FOLLOW)).isFalse()

    // Learn's mouth demo on the Flapping page: the sounds in words, no drawing and no "Play the movement".
    phono.resetStacks()
    phono.tab(Tab.LEARN)
    phono.open(PhenomenonKey(ChangeLabel("flapping")))
    sweep.waitForTag(LearnTags.PHENOMENON_LIST)
    compose.onNodeWithTag(LearnTags.PHENOMENON_LIST).performScrollToNode(hasTestTag(LearnTags.PHENOMENON_MOUTH))
    sweep.waitForTag(LearnTags.PHENOMENON_MOUTH)
    assertThat(sweep.has(LearnTags.PHENOMENON_MOUTH_DRAWING)).isFalse()
    assertThat(sweep.has(LearnTags.PHENOMENON_MOUTH_PLAY)).isFalse()
    assertThat(sweep.has(LearnTags.PHENOMENON_MOUTH_CHART)).isTrue()

    // The IPA symbol sheet: the name and what the mouth does, no drawing.
    phono.open(IpaChartKey(symbol = "ɾ"))
    sweep.waitForTag(LearnTags.IPA_SHEET)
    sweep.waitForTag(LearnTags.IPA_SHEET_NAME)
    // What the mouth does: its own line, or inside the glossary's text when that already says it (LearnLogic).
    sweep.waitFor(hasTestTag(LearnTags.IPA_SHEET_CUE) or hasTestTag(LearnTags.IPA_SHEET_BODY))
    assertThat(sweep.has(LearnTags.IPA_SHEET_MOUTH)).isFalse()
  }

  @Test
  fun withoutARecordSectionStepFiveIsShadowingOnlyAndTheMoreSheetHasNoRecordItem() {
    assertThat(record.isPresent).isFalse()
    val id = runBlocking { seeder.seedAudioClip(TITLE, RULES_3) }
    phono.launch()
    val lesson = LessonRobot(compose, phono)
    lesson.openFull(id, segment = 0, word = 4)
    lesson.waitForWord("water")
    if (!lesson.isOpen(LessonStep.PRACTICE)) lesson.tapStep(LessonStep.PRACTICE)
    sweep.waitForTag(LessonTags.PRACTICE_PANEL)
    assertThat(sweep.has(LessonTags.RECORD)).isFalse()

    openMoreSheet(id)
    assertThat(sweep.has(WatchTags.MORE_RECORD)).isFalse()
    assertThat(sweep.has(WatchTags.RECORD_SHEET)).isFalse()
  }

  @Test
  fun withoutPhraseDetailsTheMoreSheetHasNoPhraseDetailsItem() {
    assertThat(phrase.isPresent).isFalse()
    val id = runBlocking { seeder.seedAudioClip(TITLE, RULES_3) }
    phono.launch()
    openMoreSheet(id)
    assertThat(sweep.has(WatchTags.MORE_PHRASE_DETAILS)).isFalse()
  }

  @Test
  fun withoutATranscriptTabTheClipPageHasShortsAndSummaryOnly() {
    assertThat(transcript.isPresent).isFalse()
    val id = aClip()
    phono.launch()
    openClipPage(id)
    sweep.waitForTag(LibraryTags.tab(ClipTab.SHORTS))
    sweep.waitForTag(LibraryTags.tab(ClipTab.SUMMARY))
    assertThat(sweep.has(LibraryTags.tab(ClipTab.TRANSCRIPT))).isFalse()
  }

  @Test
  fun withoutInsightsHomeHasNoInsightsCardAndLearnNoInsightsEntry() {
    assertThat(insights.isPresent).isFalse()
    val id = aClip()
    phono.launch()
    // Home with a clip on the phone: every block it can show is there, and no Insights card.
    sweep.waitForTag(HomeTags.shelfCard(id), SYNC_WAIT_MS)
    sweep.waitForTag(HomeTags.block("practice"))
    assertThat(sweep.has(HomeTags.block("insights"))).isFalse()
    assertThat(sweep.has(HomeTags.INSIGHTS)).isFalse()

    phono.tab(Tab.LEARN)
    sweep.waitForTag(LearnTags.LINK_IPA)
    sweep.waitForTag(LearnTags.LINK_GLOSSARY)
    assertThat(sweep.has(LearnTags.LINK_INSIGHTS)).isFalse()
  }

  @Test
  fun withoutReductionMetersTheSummaryGoesFromItsChangesToAboutThisClip() {
    assertThat(meters.isPresent).isFalse()
    val id = aClip()
    phono.launch()
    openClipPage(id)
    sweep.tap(LibraryTags.tab(ClipTab.SUMMARY))
    val list = compose.onNodeWithTag(LibraryTags.CLIP_LIST)
    list.performScrollToNode(hasTestTag(LibraryTags.ABOUT))
    sweep.waitForTag(LibraryTags.ABOUT)
    // "About this clip" to the middle of the list, so the rows above it are on screen with it.
    val viewport = list.fetchSemanticsNode().boundsInRoot
    val aboutTop = node(LibraryTags.ABOUT).positionInRoot.y
    list.performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, aboutTop - viewport.center.y) }
    compose.waitForIdle()

    // The Summary's tagged elements in reading order: the last one before "About this clip" is a change row.
    val tags = compose.onNodeWithTag(LibraryTags.CLIP_LIST, useUnmergedTree = true).fetchSemanticsNode().tagsInOrder()
    val at = tags.indexOf(LibraryTags.ABOUT)
    assertWithMessage("\"About this clip\" among the Summary's elements $tags").that(at).isGreaterThan(0)
    val lastChange = tags[at - 1]
    assertWithMessage("the element before \"About this clip\" is a change ($tags)").that(lastChange).startsWith(CHANGE_ROW)

    // Where they are: nothing at all, a meters block with no tag or no words included, lies between the last change
    // row (with its hairline and the room its focus ring takes around it, CR-A11Y-2) and "About this clip".
    val row = node(lastChange)
    val about = node(LibraryTags.ABOUT)
    val rowBottom = row.positionInRoot.y + row.size.height
    val gapDp = (about.positionInRoot.y - rowBottom) / density
    assertWithMessage("dp between the last change row ($lastChange) and \"About this clip\"").that(gapDp)
      .isAtMost(PhonoSizes.hairline.value + PhonoSizes.focusOffset.value + GAP_TOLERANCE_DP)
    // The change row's hairline is a node too: a background says its shape, and nothing else.
    val between = compose.onAllNodes(hasAnyAncestor(hasTestTag(LibraryTags.CLIP_LIST)), useUnmergedTree = true)
      .fetchSemanticsNodes()
      .filter { it.positionInRoot.y >= rowBottom && it.positionInRoot.y + it.size.height <= about.positionInRoot.y }
      .filter { node -> node.size.height > 0 && node.config.any { (key, _) -> key != SemanticsProperties.Shape } }
    assertWithMessage("nodes of the Summary between its changes and \"About this clip\"").that(between.map { it.config })
      .isEmpty()
  }

  /** The one node tagged [tag], in the unmerged tree. */
  private fun node(tag: String): SemanticsNode =
    compose.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode()

  /** Finished clip with every change (WP-12's synthetic analysis), brought to this phone. */
  private fun aClip(): JobId {
    seeder.computer.clips = FixtureClips.synthetic(words = WORDS, phrases = PHRASES)
    return runBlocking { seeder.seedLibrary("Ordering coffee", video = false).single() }
  }

  private fun openClipPage(id: JobId) {
    val key = ClipKey(id)
    phono.open(key)
    phono.assertShown(key)
    sweep.waitForTag(LibraryTags.CLIP_TITLE)
  }

  /** The feed in order on [id], its coach marks dismissed, then the More sheet of the short on screen. */
  private fun openMoreSheet(id: JobId) {
    phono.resetStacks()
    val watch = WatchRobot(compose, phono)
    watch.openInOrder(id)
    watch.dismissCoachMarks()
    // A still card: the one short of this clip does not end and replay under the sheet.
    sweep.pauseTheShort()
    sweep.activate(hasTestTag(WatchTags.MORE) and hasAnyAncestor(hasTestTag(WatchTags.page(watch.current() - 1))))
    sweep.waitForTag(WatchTags.MORE_SHEET)
    sweep.waitForTag(WatchTags.MORE_CLIP_PAGE)
    sweep.waitForTag(WatchTags.MORE_MARKS)
  }

  /** The words of every node whose tag starts with [prefix], in the merged tree. */
  private fun wordsOfEach(prefix: String): List<String> =
    compose.onAllNodes(SemanticsMatcher("tagged $prefix…") { it.config.getOrNull(SemanticsProperties.TestTag)?.startsWith(prefix) == true })
      .fetchSemanticsNodes()
      .map { node ->
        (node.config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() +
          node.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text }).joinToString(" ")
      }

  /** The test tags of this node and of every node inside it, in reading (composition) order. */
  private fun SemanticsNode.tagsInOrder(): List<String> =
    listOfNotNull(config.getOrNull(SemanticsProperties.TestTag)) + children.flatMap { it.tagsInOrder() }

  private companion object {
    const val LIMIT_S = 180L
    const val WORDS = 300
    const val PHRASES = 60
    const val SYNC_WAIT_MS = 30_000L
    const val TITLE = "Two friends at the lake"

    /** The prefix of the Summary's change rows (`LibraryTags.change`, "library.clip.change."). */
    val CHANGE_ROW: String = LibraryTags.change(ChangeLabel(""))

    /** A change row ends with its hairline (`PhonoSizes.hairline`); this much more for rounding to whole pixels. */
    const val GAP_TOLERANCE_DP = 1f

    /** WP-12's rules-3 clip data: "Did you get the water?" (flapping on "water"). */
    val RULES_3 = FixtureClips.of(AnalysisFixtures.Variant.RULES_3)
  }
}
