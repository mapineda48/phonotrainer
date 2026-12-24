package com.mapineda48.phonotrainer.feature.watch

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.mapineda48.phonotrainer.core.designsystem.component.CoachMarkSlip
import com.mapineda48.phonotrainer.core.designsystem.component.CoachPointer
import com.mapineda48.phonotrainer.core.designsystem.component.Notice
import com.mapineda48.phonotrainer.core.designsystem.component.NoticeKind
import com.mapineda48.phonotrainer.core.designsystem.icons.PhonoIcons
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoRadius
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoSpacing
import com.mapineda48.phonotrainer.core.designsystem.theme.PhonoTheme
import com.mapineda48.phonotrainer.core.domain.model.AppError
import com.mapineda48.phonotrainer.core.domain.model.CaptionMode
import com.mapineda48.phonotrainer.core.domain.model.FeedPlaybackState
import com.mapineda48.phonotrainer.core.domain.model.WordRef
import com.mapineda48.phonotrainer.core.ui.CoachMark
import com.mapineda48.phonotrainer.core.ui.LoadingGate
import com.mapineda48.phonotrainer.core.ui.R as UiR
import com.mapineda48.phonotrainer.core.ui.UiTags
import com.mapineda48.phonotrainer.core.ui.a11y.shortSemantics
import kotlin.math.min
import kotlin.math.roundToInt

/** What a short card can ask for; every gesture has one of these as its button or accessibility action. */
@Immutable
internal data class CardCallbacks(
  val onTogglePlay: () -> Unit = {},
  val onReplay: () -> Unit = {},
  val onHold: (Boolean) -> Unit = {},
  val onSpeed: () -> Unit = {},
  val onSlower: () -> Unit = {},
  val onLoop: () -> Unit = {},
  val onShadow: () -> Unit = {},
  val onSave: () -> Unit = {},
  val onMore: () -> Unit = {},
  val onWord: (WordRef) -> Unit = {},
  val onLoopPhrase: (Int) -> Unit = {},
  val onSeek: (Float) -> Unit = {},
  val onPlayWord: () -> Unit = {},
  val onSlowly: () -> Unit = {},
  val onOpenChange: () -> Unit = {},
  val onOpenClip: () -> Unit = {},
  val onShowWords: () -> Unit = {},
  val onShowCaptions: () -> Unit = {},
  val onExplain: (String) -> Unit = {},
  val onDismissCoach: (WatchCoachMark) -> Unit = {},
  val onNext: () -> Unit = {},
  val onPrevious: () -> Unit = {},
)

/**
 * One short (spec F-06 and F-07, design 9.8): reading order header (the screen's) → media → spotlight slip →
 * captions → rail → progress → clip line, and the first visit's coach mark over the picture. A portrait video fills the
 * card with the caption slip and the rail capsule over it (design 9.5). At font scale 1.3 and above the rail becomes the
 * two-row action bar and the slip compacts (design 9.6). For TalkBack the card is one node with its summary and the
 * custom actions of F-07-AC11.
 */
@Composable
internal fun ShortCard(
  page: FeedPage.Short,
  state: WatchUiState,
  current: Boolean,
  positionMs: () -> Long,
  volumeMuted: Boolean,
  surface: @Composable (Modifier, ContentScale) -> Unit,
  callbacks: CardCallbacks,
  modifier: Modifier = Modifier,
) {
  val content = state.contents[page.id]
  val playback = if (current) state.playback else IdleFor(page)
  val playhead: State<Long> = if (current) {
    rememberPlayhead(positionMs, playback.playing, key = state.seekTick to playback)
  } else {
    remember(page.key) { mutableLongStateOf(page.info.playStartMs) }
  }
  val failed = page.id.jobId in state.failed || (current && playback.error is AppError.Media.AudioMissing)
  val decodeFailed = current && playback.error is AppError.Media.VideoDecode
  val look = mediaLook(page.media, decodeFailed)
  val largeText = LocalDensity.current.fontScale >= LARGE_TEXT
  val saved = page.id in state.saved
  val actions = cardActions(
    speed = playback.speed,
    loop = playback.loop,
    saved = saved,
    onReplay = callbacks.onReplay,
    onSpeed = callbacks.onSpeed,
    onLoop = callbacks.onLoop,
    onShadow = callbacks.onShadow,
    onSave = callbacks.onSave,
    onMore = callbacks.onMore,
  )
  val summary = cardSummary(page, content)
  val a11yActions = listOf(
    CustomAccessibilityAction(stringResource(if (playback.playing) R.string.watch_action_pause else R.string.watch_action_play)) {
      callbacks.onTogglePlay(); true
    },
    CustomAccessibilityAction(stringResource(R.string.watch_next_short)) { callbacks.onNext(); true },
    CustomAccessibilityAction(stringResource(R.string.watch_previous_short)) { callbacks.onPrevious(); true },
    CustomAccessibilityAction(stringResource(R.string.watch_action_replay)) { callbacks.onReplay(); true },
    CustomAccessibilityAction(stringResource(R.string.watch_action_slower)) { callbacks.onSlower(); true },
    CustomAccessibilityAction(stringResource(R.string.watch_action_lesson)) {
      (content?.spotlight?.word ?: content?.phrases?.firstOrNull()?.words?.firstOrNull()?.ref)?.let(callbacks.onWord); true
    },
    CustomAccessibilityAction(stringResource(if (saved) R.string.watch_action_unsave else R.string.watch_action_save)) {
      callbacks.onSave(); true
    },
  )
  val talk = CardTalk(summary, a11yActions)
  // The mark explains what the card shows: it waits for the card's words, like the captions it points at, and for a
  // card that plays (a failed short's notice stays in view; the mark shows on the next short).
  val coach = state.coachMark.takeIf { current && content != null && !failed }?.let { mark ->
    CardCoach(mark, onDismiss = { callbacks.onDismissCoach(mark) })
  }
  val cardModifier = modifier.fillMaxSize()
  if (look == MediaLook.PORTRAIT_VIDEO && !failed) {
    PortraitCard(page, state, current, content, playhead, playback, look, largeText, actions, volumeMuted, surface, callbacks, talk, coach, cardModifier)
  } else {
    StandardCard(page, state, current, content, playhead, playback, look, failed, largeText, actions, volumeMuted, surface, callbacks, talk, coach, cardModifier)
  }
}

/** The Watch coach mark a card shows (spec F-01 item 4, design 9.23) and what its "Got it" does. */
private class CardCoach(val mark: WatchCoachMark, val onDismiss: () -> Unit)

/**
 * The Watch coach mark's slip (design 9.23) inside [padding]: one at a time, never pausing, never on a timer. It floats
 * over the picture, the one thing design 9.5 lets over it, where each card type places it ([PictureCoachMark],
 * [SlipWithCoachMark]); its pointer points down at the words (the mark about the picture itself, "Press and hold", has
 * none). So it is on screen (F-01-AC4) and "Got it" takes a touch whatever the captions show while the short plays:
 * they follow the word being said (design 9.4), and a mark inside their scrolling area stayed below their fold.
 *
 * A touch on the slip stops there, so tapping its words never pauses or slows the short under it; [padding] takes none,
 * so the picture beside and around the slip still plays, pauses and slows down (F-07-AC4).
 */
@Composable
private fun CoachSlip(coach: CardCoach, padding: PaddingValues) {
  val mark = coachMarkOf(coach.mark)
  CoachMarkSlip(
    title = mark.title,
    body = mark.body,
    gotItLabel = stringResource(UiR.string.ui_coach_got_it),
    onGotIt = coach.onDismiss,
    icon = mark.icon ?: PhonoIcons.Tip,
    pointer = if (coach.mark == WatchCoachMark.HOLD_SLOW) CoachPointer.NONE else CoachPointer.BOTTOM,
    gotItModifier = Modifier.testTag(UiTags.COACH_GOT_IT),
    // An input node that takes every touch on the slip, inside the padding: the picture under it never gets one.
    modifier = Modifier.padding(padding).pointerInput(Unit) {}.testTag(WatchTags.COACH),
  )
}

/**
 * [StandardCard]'s coach mark: its foot on the picture's lower edge, pointing down at the slip and the captions. The
 * picture is the 16:9 footprint at the top of the card ([MEDIA_RATIO], as [StandardCard] lays out the media), or the
 * whole card when the card is wider than that (a phone on its side). Where the mark is taller than the picture (large
 * text), it starts at the card's top and covers the start of the slip until "Got it"; it never leaves the card.
 */
@Composable
private fun PictureCoachMark(coach: CardCoach) {
  Layout(
    content = { CoachSlip(coach, PaddingValues(PhonoSpacing.gutter)) },
    modifier = Modifier.fillMaxSize(),
  ) { measurables, constraints ->
    val mark = measurables.single().measure(constraints.copy(minWidth = 0, minHeight = 0))
    val picture = min((constraints.maxWidth / MEDIA_RATIO).roundToInt(), constraints.maxHeight)
    layout(constraints.maxWidth, constraints.maxHeight) {
      mark.place(0, footOn(picture, mark.height, constraints.maxHeight))
    }
  }
}

/**
 * [PortraitCard]'s caption slip ([slip], one layout) at the bottom of the picture and, while one shows, the coach mark
 * standing on it: its foot on the slip's top edge, pointing down at the slip's words, inside [markPadding] (as wide as
 * the slip, so it stays clear of the rail capsule beside it). Where the room above the slip is shorter than the mark
 * (large text, a short card), it starts at the picture's top and covers the start of the slip until "Got it".
 */
@Composable
private fun SlipWithCoachMark(coach: CardCoach?, markPadding: PaddingValues, slip: @Composable () -> Unit) {
  Layout(
    content = {
      slip()
      if (coach != null) CoachSlip(coach, markPadding)
    },
    modifier = Modifier.fillMaxSize(),
  ) { measurables, constraints ->
    val loose = constraints.copy(minWidth = 0, minHeight = 0)
    val words = measurables.first().measure(loose)
    val mark = measurables.getOrNull(1)?.measure(loose)
    layout(constraints.maxWidth, constraints.maxHeight) {
      val wordsTop = constraints.maxHeight - words.height
      words.place(0, wordsTop)
      mark?.place(0, footOn(wordsTop, mark.height, constraints.maxHeight))
    }
  }
}

/** The top of a mark [height] tall whose foot sits on [anchor] in a space [space] tall, never out of that space. */
private fun footOn(anchor: Int, height: Int, space: Int): Int =
  (anchor - height).coerceIn(0, (space - height).coerceAtLeast(0))

@Composable
private fun StandardCard(
  page: FeedPage.Short,
  state: WatchUiState,
  current: Boolean,
  content: ShortContent?,
  playhead: State<Long>,
  playback: FeedPlaybackState,
  look: MediaLook,
  failed: Boolean,
  largeText: Boolean,
  actions: List<CardAction>,
  volumeMuted: Boolean,
  surface: @Composable (Modifier, ContentScale) -> Unit,
  callbacks: CardCallbacks,
  talk: CardTalk,
  coach: CardCoach?,
  modifier: Modifier,
) {
  Box(modifier) {
    Column(Modifier.fillMaxSize()) {
      if (failed) {
        Box(
          Modifier
            .fillMaxWidth()
            .aspectRatio(MEDIA_RATIO)
            .background(PhonoTheme.colors.page)
            .shortSemantics(talk.summary, talk.actions),
          contentAlignment = Alignment.Center,
        ) {
          Notice(
            body = stringResource(R.string.watch_short_failed),
            kind = NoticeKind.CAUTION,
            live = true,
            modifier = Modifier.padding(PhonoSpacing.feedGutter).testTag(WatchTags.ERROR),
          )
        }
      } else {
        MediaArea(
          page = page,
          look = look,
          content = content,
          playhead = playhead,
          current = current,
          playback = playback,
          awaitingSound = state.awaitingSound,
          surface = surface,
          onTogglePlay = callbacks.onTogglePlay,
          onReplay = callbacks.onReplay,
          onHold = callbacks.onHold,
          modifier = Modifier.fillMaxWidth().aspectRatio(MEDIA_RATIO),
          summary = talk.summary,
          summaryActions = talk.actions,
        )
      }
      Row(Modifier.weight(1f).fillMaxWidth()) {
        BoxWithConstraints(
          Modifier.weight(1f).padding(start = PhonoSpacing.feedGutter, end = PhonoSpacing.s4, top = PhonoSpacing.s10),
        ) {
          val room = maxHeight
          Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s8)) {
            TextBlock(page, state, current, content, playhead, largeText, volumeMuted, callbacks, Modifier.weight(1f), room)
          }
        }
        if (!largeText) ActionRail(actions, Modifier.padding(top = PhonoSpacing.s8, end = PhonoSpacing.s4))
      }
      Column(
        Modifier.padding(horizontal = PhonoSpacing.feedGutter, vertical = PhonoSpacing.s4),
        verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s4),
      ) {
        ProgressRow(content, playhead, playback.playing, callbacks.onTogglePlay, callbacks.onSeek)
        if (largeText) ActionBar(actions)
        ClipLine(page, content?.clipTitle, playback.trackFallback.takeIf { current }, callbacks.onOpenClip)
      }
    }
    if (coach != null) PictureCoachMark(coach)
  }
}

@Composable
private fun PortraitCard(
  page: FeedPage.Short,
  state: WatchUiState,
  current: Boolean,
  content: ShortContent?,
  playhead: State<Long>,
  playback: FeedPlaybackState,
  look: MediaLook,
  largeText: Boolean,
  actions: List<CardAction>,
  volumeMuted: Boolean,
  surface: @Composable (Modifier, ContentScale) -> Unit,
  callbacks: CardCallbacks,
  talk: CardTalk,
  coach: CardCoach?,
  modifier: Modifier,
) {
  val colors = PhonoTheme.colors
  // The slip, and the coach mark standing on it, end clear of the rail capsule; at large text the rail is the bar.
  val slipEnd = if (largeText) PhonoSpacing.s8 else RAIL_CLEARANCE
  Column(modifier) {
    Box(Modifier.weight(1f).fillMaxWidth()) {
      MediaArea(
        page = page,
        look = look,
        content = content,
        playhead = playhead,
        current = current,
        playback = playback,
        awaitingSound = state.awaitingSound,
        surface = surface,
        onTogglePlay = callbacks.onTogglePlay,
        onReplay = callbacks.onReplay,
        onHold = callbacks.onHold,
        modifier = Modifier.fillMaxSize(),
        summary = talk.summary,
        summaryActions = talk.actions,
      )
      val markPadding = PaddingValues(
        start = PhonoSpacing.s8,
        top = PhonoSpacing.s8,
        end = slipEnd,
        bottom = PhonoSpacing.s8,
      )
      SlipWithCoachMark(coach, markPadding) {
        // The caption slip: an opaque sheet at the bottom left, so captions stay legible over any picture.
        Column(
          Modifier
            .padding(start = PhonoSpacing.s8, bottom = PhonoSpacing.s8, end = slipEnd)
            .clip(RoundedCornerShape(topEnd = PhonoRadius.large))
            .background(colors.sheet)
            .testTag(WatchTags.CAPTION_SLIP)
            .padding(PhonoSpacing.s10)
            .fillMaxWidth(),
          verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s6),
        ) {
          TextBlock(page, state, current, content, playhead, largeText = true, volumeMuted, callbacks, Modifier)
        }
      }
      if (!largeText) {
        ActionRail(
          actions,
          Modifier
            .align(Alignment.CenterEnd)
            .padding(end = PhonoSpacing.s4)
            .width(72.dp)
            .clip(RoundedCornerShape(36.dp))
            .background(colors.sheet)
            .padding(vertical = PhonoSpacing.s6),
        )
      }
    }
    Column(
      Modifier.padding(horizontal = PhonoSpacing.feedGutter, vertical = PhonoSpacing.s4),
      verticalArrangement = Arrangement.spacedBy(PhonoSpacing.s4),
    ) {
      ProgressRow(content, playhead, playback.playing, callbacks.onTogglePlay, callbacks.onSeek)
      if (largeText) ActionBar(actions)
      ClipLine(page, content?.clipTitle, playback.trackFallback.takeIf { current }, callbacks.onOpenClip)
    }
  }
}

/** The slip, the captions and the volume notice: the card's words (the coach mark floats over the card). */
@Composable
private fun TextBlock(
  page: FeedPage.Short,
  state: WatchUiState,
  current: Boolean,
  content: ShortContent?,
  playhead: State<Long>,
  largeText: Boolean,
  volumeMuted: Boolean,
  callbacks: CardCallbacks,
  modifier: Modifier,
  room: Dp = Dp.Infinity,
) {
  LoadingGate(loading = content == null, label = stringResource(R.string.watch_loading)) {
    val c = content ?: return@LoadingGate
    val slip = c.spotlight
    if (slip != null) {
      // The captions are what the short is for: when the whole slip would leave them less than [CAPTION_ROOM], the
      // slip takes its compact form (design 9.3: chips, word, IPA; the cue and the buttons are in the lesson the slip
      // opens), as it does at large text. Measured once in full; a compact slip never measures itself back to full.
      var fullHeight by remember(slip) { mutableIntStateOf(0) }
      val density = LocalDensity.current
      val tooTall = fullHeight > 0 && with(density) { fullHeight.toDp() } + CAPTION_ROOM > room
      val compact = largeText || tooTall
      SpotlightSlipCard(
        slip = slip,
        playhead = playhead,
        savedTag = page.savedTag,
        compact = compact,
        modifier = if (compact) Modifier else Modifier.onSizeChanged { fullHeight = it.height },
        onOpenLesson = { callbacks.onWord(slip.word) },
        onPlayWord = callbacks.onPlayWord,
        onSlowly = callbacks.onSlowly,
        onOpenChange = callbacks.onOpenChange,
      )
    } else {
      NoSpotlightLine()
    }
    val longPhrase = c.phrases.any { it.words.size > LONG_PHRASE_WORDS }
    Captions(
      content = c,
      playhead = playhead,
      mode = state.settings.captions,
      listenFirst = state.settings.listenFirst,
      revealed = if (current) state.revealed else emptySet(),
      compact = largeText || state.settings.captions == CaptionMode.IPA || longPhrase,
      onWord = callbacks.onWord,
      onLoopPhrase = callbacks.onLoopPhrase,
      onShowWords = callbacks.onShowWords,
      onShowCaptions = callbacks.onShowCaptions,
      onExplain = callbacks.onExplain,
      modifier = modifier,
    ) {
      if (current && volumeMuted) {
        Notice(
          body = stringResource(R.string.watch_volume_zero),
          kind = NoticeKind.TIP,
          modifier = Modifier.testTag(WatchTags.VOLUME),
        )
      }
    }
  }
}

@Composable
private fun coachMarkOf(mark: WatchCoachMark): CoachMark = when (mark) {
  WatchCoachMark.SWIPE -> CoachMark(stringResource(R.string.watch_coach_swipe_title), stringResource(R.string.watch_coach_swipe_body), PhonoIcons.ChevronUp)
  WatchCoachMark.TAP_WORD -> CoachMark(stringResource(R.string.watch_coach_tap_word_title), stringResource(R.string.watch_coach_tap_word_body), PhonoIcons.Hold)
  WatchCoachMark.HOLD_SLOW -> CoachMark(stringResource(R.string.watch_coach_hold_title), stringResource(R.string.watch_coach_hold_body), PhonoIcons.Slow)
  WatchCoachMark.MARKS -> CoachMark(stringResource(R.string.watch_coach_marks_title), stringResource(R.string.watch_coach_marks_body), PhonoIcons.Legend)
}

/** The card's TalkBack summary (F-07-AC11): "Short 4 of 15, {clip}. Listen for flapping in “water”. 14 seconds." */
@Composable
internal fun cardSummary(page: FeedPage.Short, content: ShortContent?): String {
  val title = content?.clipTitle ?: stringResource(R.string.watch_clip_untitled)
  val seconds = ((page.info.playEndMs - page.info.playStartMs + 500) / 1000).toInt()
  val duration = pluralStringResource(R.plurals.watch_seconds, seconds, seconds)
  val slip = content?.spotlight
  return if (slip != null) {
    val word = if (slip.nextWordText != null) "${slip.wordText} ${slip.nextWordText}" else slip.wordText
    stringResource(R.string.watch_summary_spotlight, page.info.ordinal, page.info.ofTotal, title, slip.changeName, word, duration)
  } else {
    stringResource(R.string.watch_summary_plain, page.info.ordinal, page.info.ofTotal, title, duration)
  }
}

/**
 * What TalkBack meets first on a card (F-07-AC11, design 9.8): the summary and the custom actions, on the card's
 * picture (or on its failure notice), so the slip, the words, the rail and the coach mark stay their own nodes.
 */
private data class CardTalk(val summary: String, val actions: List<CustomAccessibilityAction>)

/** The state a card that is not current draws: paused at its start. */
private fun IdleFor(page: FeedPage.Short): FeedPlaybackState = IdlePlayback.copy(index = page.queueIndex)

/** From this font scale the rail becomes the action bar and the slip compacts (design 9.6). */
internal const val LARGE_TEXT = 1.3f

/** What the captions keep under the slip at least: three 46 dp caption line boxes (design 9.4) and their gaps. */
private val CAPTION_ROOM = 160.dp

/** A phrase this long drops the dimmed phrases first (design 9.4 overflow). */
private const val LONG_PHRASE_WORDS = 14

/** What a portrait card's caption slip leaves at its end for the rail capsule: its 72 dp, its 4 dp inset and a gap. */
private val RAIL_CLEARANCE = 84.dp

/** The media footprint of a landscape video and of the drum (design 7.3, 9.5). */
private const val MEDIA_RATIO = 16f / 9f
