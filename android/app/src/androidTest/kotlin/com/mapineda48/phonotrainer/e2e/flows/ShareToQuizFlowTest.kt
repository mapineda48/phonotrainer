package com.mapineda48.phonotrainer.e2e.flows

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.domain.api.NotificationPermissionAsker
import com.mapineda48.phonotrainer.core.domain.api.RequestRepository
import com.mapineda48.phonotrainer.core.domain.model.ChangeLabel
import com.mapineda48.phonotrainer.core.domain.model.ClipAvailability
import com.mapineda48.phonotrainer.core.domain.model.JobId
import com.mapineda48.phonotrainer.core.domain.model.Request
import com.mapineda48.phonotrainer.core.domain.model.RequestKind
import com.mapineda48.phonotrainer.core.domain.model.RequestState
import com.mapineda48.phonotrainer.core.navigation.LessonKey
import com.mapineda48.phonotrainer.core.navigation.LessonOrigin
import com.mapineda48.phonotrainer.core.navigation.LessonPresentation
import com.mapineda48.phonotrainer.core.navigation.PhenomenonKey
import com.mapineda48.phonotrainer.core.navigation.PracticeKey
import com.mapineda48.phonotrainer.core.navigation.RequestsKey
import com.mapineda48.phonotrainer.core.navigation.Tab
import com.mapineda48.phonotrainer.core.navigation.WatchKey
import com.mapineda48.phonotrainer.core.testing.computer.FakeMedia
import com.mapineda48.phonotrainer.core.testing.computer.FixtureClips
import com.mapineda48.phonotrainer.core.testing.computer.JobStage
import com.mapineda48.phonotrainer.core.ui.UiTags
import com.mapineda48.phonotrainer.core.ui.component.ConnectionAction
import com.mapineda48.phonotrainer.core.ui.component.ConnectionTags
import com.mapineda48.phonotrainer.core.ui.component.QuestionTags
import com.mapineda48.phonotrainer.core.ui.component.RequestRowTags
import com.mapineda48.phonotrainer.e2e.PhonoRobot
import com.mapineda48.phonotrainer.e2e.share.ShareRobot
import com.mapineda48.phonotrainer.e2e.watch.WatchRobot
import com.mapineda48.phonotrainer.feature.learn.LearnTags
import com.mapineda48.phonotrainer.feature.lesson.LessonTags
import com.mapineda48.phonotrainer.feature.practice.PracticeTags
import com.mapineda48.phonotrainer.feature.requests.RequestsTags
import com.mapineda48.phonotrainer.feature.share.R as ShareR
import com.mapineda48.phonotrainer.feature.share.ShareTags
import com.mapineda48.phonotrainer.feature.watch.R as WatchR
import com.mapineda48.phonotrainer.feature.watch.WatchTags
import dagger.hilt.android.testing.HiltAndroidTest
import javax.inject.Inject
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Test

/**
 * share → requests → sync → watch → lesson → quiz (work-plan WP-19 Proof; spec SC-13 automated, with TalkBack's
 * actions; F-19, F-20, F-21, F-06, F-07, F-10, F-15, F-17), on the whole real stack and this test's fake computer.
 *
 * With touch exploration on (what TalkBack turns on: no autoplay, a share sheet that never closes by itself), every
 * action is TalkBack's: a node's click action ([activate]), a card's custom action, Back. A link shared by another app
 * becomes a request on this phone, the queue sends it, the computer analyzes it while Requests follows it, a sync pass
 * brings the clip, the request's "Watch" opens its shorts, "Play" plays them and "Next short" moves on, the spotlight
 * word opens its lesson, the lesson's "Learn about" leads to the change's page and its "Practice", and a question of
 * that practice is answered. Only the computer's address was contacted (X-AC1).
 */
@OptIn(ExperimentalTestApi::class)
@HiltAndroidTest
class ShareToQuizFlowTest : FlowTest() {
  @Inject lateinit var requests: RequestRepository

  @Inject lateinit var notifications: NotificationPermissionAsker

  @Test
  fun aSharedLinkIsAnalyzedSyncedWatchedStudiedAndQuizzedWithTalkBacksActions() {
    hilt.inject()
    runBlocking {
      settings.update { it.copy(welcomeDone = true) }
      seeder.pair()
    }
    val share = ShareRobot(compose, requests)
    // Without touch exploration the flow would not be TalkBack's, so it fails rather than prove less (SC-13).
    assertWithMessage("touch exploration turned on (SC-13 needs it; this device refused it)")
      .that(share.touchExploration(true)).isTrue()
    try {
      val request = shareTheLink(share)
      phono.launch()
      val clip = followTheRequestUntilItsClipIsOnThisPhone(request)
      watchItsShorts(clip)
      val change = openTheSpotlightWordsLesson(clip)
      answerAQuestionOfItsPractice(change)
    } finally {
      share.touchExploration(false)
      share.finishSheets()
      share.finishSharingApp()
    }
    assertOnlyTheComputerWasContacted()
  }

  /** SH-AC3, SH-AC5: the sheet adds the link, which waits on this phone until the queue sends it. */
  private fun shareTheLink(share: ShareRobot): Request {
    share.shareText("Great scene $LINK", subject = "Great scene")
    // The first request of a fresh install asks about notifications (F-23) when notifications are not allowed yet
    // and were never asked about: the asker says so before the request is stored, and then it is answered "Not now".
    val asks = notifications.shouldAsk.value
    activate(ShareTags.PRIMARY)
    if (asks) {
      compose.waitUntilAtLeastOneExists(hasText(words(ShareR.string.share_notify_title)), PhonoRobot.TIMEOUT_MS)
      activate(hasText(words(ShareR.string.share_not_now)) and hasClickAction())
    }
    compose.waitUntilAtLeastOneExists(hasTestTag(ShareTags.DONE), PhonoRobot.TIMEOUT_MS)
    // With TalkBack on the sheet stays until the learner leaves it (A-11).
    share.back()
    share.awaitClosed()
    val stored = share.awaitRequests { it.size == 1 }.single()
    assertThat(stored.kind).isEqualTo(RequestKind.LINK)
    assertThat(stored.link).isEqualTo(LINK)
    driveUntil("The shared link reaching the computer", syncPass = false) { queue().single().jobId != null }
    assertThat(computer.jobsWithKey(stored.id)).hasSize(1)
    return queue().single()
  }

  /**
   * F-03 and F-20: Home's status card counts the request on the computer and opens Requests; the computer analyzes and
   * finishes the clip, and a sync pass brings it to this phone while Requests shows it.
   */
  private fun followTheRequestUntilItsClipIsOnThisPhone(sent: Request): JobId {
    val job = checkNotNull(sent.jobId)
    computer.progress(job, JobStage.TRANSCRIBE, percent = ANALYZING_PERCENT)
    driveUntil("The request analyzing on the computer") { queue().single().state == RequestState.ANALYZING }
    activate(ConnectionTags.action(ConnectionAction.SEE_REQUESTS))
    phono.assertShown(RequestsKey)
    phono.waitForTag(RequestsTags.request(sent.id))

    computer.finishJob(job, title = TITLE, media = FakeMedia.AUDIO, content = seeder.playable(TITLE, CLIP_DATA))
    driveUntil("The clip on this phone") {
      queue().single().state == RequestState.ON_PHONE &&
        runBlocking { clips.clip(job).first() }?.summary?.availability == ClipAvailability.OnThisPhone
    }
    return job
  }

  /** F-20's "Watch" on the request, then the feed: nothing plays until "Play" (A-08), and "Next short" moves on. */
  private fun watchItsShorts(job: JobId) {
    val watch = WatchRobot(compose, phono)
    activate(hasTestTag(RequestRowTags.WATCH) and hasAnyAncestor(hasTestTag(RequestsTags.request(queue().single().id))))
    phono.assertShown(WatchKey())
    watch.waitForPosition(1)
    dismissCoachMarks()
    activate(hasTestTag(WatchTags.PLAY_PAUSE) and onPage(0), useUnmergedTree = true)
    watch.waitForPlaying(true)
    watch.cardAction(words(WatchR.string.watch_next_short), +1)
    assertThat(watch.current()).isEqualTo(2)
    watch.cardAction(words(WatchR.string.watch_previous_short), -1)
    assertThat(watch.current()).isEqualTo(1)
    assertThat(detail(job)?.summary?.title).isEqualTo(TITLE)
  }

  /** F-07: the spotlight slip opens the lesson of its word over the feed; its first change is returned. */
  private fun openTheSpotlightWordsLesson(job: JobId): ChangeLabel {
    activate(hasTestTag(WatchTags.SLIP) and onPage(0))
    phono.assertShown(LessonKey(job, 0, 0, LessonOrigin.FEED, LessonPresentation.SHEET))
    phono.waitForTag(LessonTags.WORD)
    dismissCoachMarks()
    // Step 3 (open in the default "Full" guidance): one card per change of the word, each with "Learn about".
    val learnAbout = SemanticsMatcher("a \"Learn about\" of step 3") {
      it.config.getOrNull(SemanticsProperties.TestTag)?.startsWith(LEARN_ABOUT) == true
    }
    compose.waitUntilAtLeastOneExists(learnAbout, PhonoRobot.TIMEOUT_MS)
    val tag = compose.onAllNodes(learnAbout).fetchSemanticsNodes().first().config[SemanticsProperties.TestTag]
    val change = ChangeLabel(tag.removePrefix(LEARN_ABOUT))
    activate(tag)
    phono.assertShown(PhenomenonKey(change))
    return change
  }

  /** F-15's "Practice" on the change's page, then F-17: a session on it starts and its first question is answered. */
  private fun answerAQuestionOfItsPractice(change: ChangeLabel) {
    activate(LearnTags.PHENOMENON_PRACTICE, list = LearnTags.PHENOMENON_LIST)
    phono.assertShown(PracticeKey(change.value))
    dismissCoachMarks()
    compose.waitUntilAtLeastOneExists(hasTestTag(PracticeTags.START), INDEX_TIMEOUT_MS)
    activate(PracticeTags.START)
    compose.waitUntilAtLeastOneExists(hasTestTag(QuestionTags.PROMPT), INDEX_TIMEOUT_MS)
    dismissCoachMarks()
    val option = SemanticsMatcher("an option of the question") { node ->
      val optionTag = node.config.getOrNull(SemanticsProperties.TestTag)
      optionTag != null && optionTag.startsWith(OPTION) && !optionTag.endsWith(MARK)
    }
    compose.waitUntilAtLeastOneExists(option, PhonoRobot.TIMEOUT_MS)
    val first = compose.onAllNodes(option).fetchSemanticsNodes().first().config[SemanticsProperties.TestTag]
    activate(first)
    // The answer's feedback is spoken (the live line) and offers "Save" (F-17-AC4).
    compose.waitUntilAtLeastOneExists(hasTestTag(QuestionTags.LIVE), PhonoRobot.TIMEOUT_MS)
    compose.waitUntilAtLeastOneExists(hasTestTag(QuestionTags.SAVE), PhonoRobot.TIMEOUT_MS)
    assertThat(phono.isResumed()).isTrue()
    phono.assertShown(PracticeKey(change.value))
    var top: Any? = null
    phono.onNavigator { top = it.stack(Tab.PRACTICE).last() }
    assertThat(top).isEqualTo(PracticeKey(change.value))
  }

  /** "Got it" on each coach mark that shows (TalkBack reads them as dialogs, spec F-01 States). */
  private fun dismissCoachMarks() {
    repeat(COACH_MARKS) {
      if (compose.onAllNodes(hasTestTag(UiTags.COACH_GOT_IT), useUnmergedTree = true).fetchSemanticsNodes().isEmpty()) return
      activate(UiTags.COACH_GOT_IT, useUnmergedTree = true)
    }
  }

  /** Inside the feed's page [index] (In order: short n is page n − 1), not a neighbour the pager keeps composed. */
  private fun onPage(index: Int): SemanticsMatcher = hasAnyAncestor(hasTestTag(WatchTags.page(index)))

  private fun queue(): List<Request> = runBlocking { requests.requests().first() }

  private companion object {
    const val LINK = "https://youtu.be/e2eFlowShare1"
    const val TITLE = "Two friends ordering coffee"

    /** WP-12's synthetic analysis: 60 phrases with every family of change, so the first short has a spotlight. */
    val CLIP_DATA = FixtureClips.synthetic(words = 300, phrases = 60)

    const val ANALYZING_PERCENT = 40
    const val INDEX_TIMEOUT_MS = 30_000L
    const val COACH_MARKS = 4
    val LEARN_ABOUT = LessonTags.learnAbout("")
    val OPTION = QuestionTags.option("")

    /** What an option's tag gains for its mark (QuestionTags.optionMark), which is not an option to answer. */
    val MARK = QuestionTags.optionMark("").removePrefix(OPTION)
  }
}
