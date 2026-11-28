package com.mapineda48.phonotrainer.feature.library

import androidx.compose.runtime.Immutable
import com.mapineda48.phonotrainer.core.domain.model.Advice
import com.mapineda48.phonotrainer.core.domain.model.ChangeLabel
import com.mapineda48.phonotrainer.core.domain.model.ClipAvailability
import com.mapineda48.phonotrainer.core.domain.model.ClipData
import com.mapineda48.phonotrainer.core.domain.model.ClipDetail
import com.mapineda48.phonotrainer.core.domain.model.Family
import com.mapineda48.phonotrainer.core.domain.model.Reference
import com.mapineda48.phonotrainer.core.domain.model.ShortId
import com.mapineda48.phonotrainer.core.domain.model.ShortInfo
import com.mapineda48.phonotrainer.core.domain.model.ArtifactLocalState
import com.mapineda48.phonotrainer.core.domain.model.VideoAvailability
import com.mapineda48.phonotrainer.core.domain.model.familyFor
import com.mapineda48.phonotrainer.core.domain.model.remote.ArtifactRole
import com.mapineda48.phonotrainer.core.domain.model.remote.SourceKind
import java.util.Locale

/** A notice of the Clip page's header (spec F-05 states), in the order they show. */
enum class ClipNotice {
  /** Not on this phone: "Download to this phone", or offline "Download when connected". */
  NOT_HERE,

  /** "Download when connected" was tapped: it downloads the next time the computer is reachable. */
  WANTED,

  /** Corrupt local clip data: "This clip needs downloading again." */
  NEEDS_AGAIN,

  /** Its download is paused, with the reason. */
  PAUSED,

  /** Imported without audio: readable, not playable. */
  NO_AUDIO,

  VIDEO_NOT_AVAILABLE,
  VIDEO_CANNOT_PLAY,
  OLDER_RULES,
}

/** What a Shorts tab with no row says ([ClipRules.shortsNote]). */
internal enum class ShortsNote { COMES_WITH_CLIP, NO_SHORTS_YET, NOTHING_STORED, SHORTS_NOT_HERE }

/** One row of the Shorts tab (spec F-05 item 2). [words] is the spotlight's text when the clip data is readable. */
@Immutable
internal data class ShortRowState(
  val short: ShortInfo,
  val changeName: String?,
  val family: Family?,
  val words: String?,
  val seen: Boolean,
  val next: Boolean,
)

/** One row of "Changes in this clip" (spec F-05 item 4). */
@Immutable
internal data class ChangeRowState(
  val label: ChangeLabel,
  val name: String,
  val family: Family,
  val advice: Advice,
  val count: Int,
)

/**
 * The Clip page's rules as pure functions (spec F-05, v1-core).
 *
 * A clip deleted on the computer while a screen holds it ([ClipDetail.deletedOnComputer]) stays on this phone only
 * until the learner leaves its page, then goes, kept or not, and never comes again (spec F-05 States, 7.9, QT-10).
 * Meanwhile the feed leaves it out, as it does at the next swipe of a clip deleted while watching (spec F-06 States;
 * the corpus' playable clips exclude it), so its page keeps what can be read and offers nothing that plays it,
 * downloads it or waits for the computer.
 */
internal object ClipRules {
  /**
   * The header notices of [detail], in order. A clip deleted on the computer keeps only "you can read it, but not
   * listen to it": every other notice offers or promises a download, sends the learner to the computer, or says that
   * listening works, and none of these holds any more.
   */
  fun notices(detail: ClipDetail, wanted: Boolean): List<ClipNotice> {
    if (detail.deletedOnComputer) return listOfNotNull(ClipNotice.NO_AUDIO.takeIf { noAudio(detail) })
    return buildList {
      val clip = detail.summary
      when (clip.availability) {
        ClipAvailability.NotOnThisPhone -> add(if (wanted) ClipNotice.WANTED else ClipNotice.NOT_HERE)
        ClipAvailability.NeedsDownloadingAgain -> add(ClipNotice.NEEDS_AGAIN)
        is ClipAvailability.DownloadPaused -> add(ClipNotice.PAUSED)
        else -> Unit
      }
      if (noAudio(detail)) add(ClipNotice.NO_AUDIO)
      when (clip.video) {
        VideoAvailability.NotAvailableFromComputer -> add(ClipNotice.VIDEO_NOT_AVAILABLE)
        VideoAvailability.CannotPlayOnThisPhone -> add(ClipNotice.VIDEO_CANNOT_PLAY)
        else -> Unit
      }
      if (clip.olderRules) add(ClipNotice.OLDER_RULES)
    }
  }

  /**
   * The availability the header's pill shows, or null for none. A clip deleted on the computer shows only what is on
   * this phone: "Bringing to this phone", "Getting ready on your computer", a paused download and "Needs downloading
   * again" each wait for the computer, which no longer has it.
   */
  fun availabilityPill(detail: ClipDetail): ClipAvailability? {
    val availability = detail.summary.availability
    if (!detail.deletedOnComputer) return availability
    return availability.takeIf { it == ClipAvailability.OnThisPhone || it == ClipAvailability.NotOnThisPhone }
  }

  /**
   * The video's pill, or null for none (an audio-only clip has none). A clip deleted on the computer drops "Video
   * downloading" and "Video getting ready on your computer": its downloads stop and the computer makes nothing more.
   */
  fun videoPill(detail: ClipDetail): VideoAvailability? = when (val video = detail.summary.video) {
    VideoAvailability.AudioOnlyClip -> null
    is VideoAvailability.Downloading, VideoAvailability.GettingReadyOnComputer -> video.takeUnless { detail.deletedOnComputer }
    else -> video
  }

  /** Whether the header says "Kept": not for a clip deleted on the computer, which goes kept or not (spec 7.9). */
  fun showsKept(detail: ClipDetail): Boolean = detail.summary.kept && !detail.deletedOnComputer

  /**
   * Whether a short or a change of this clip opens the feed: not once the clip was deleted on the computer, whose
   * shorts the feed has already left out (spec F-06 States), so the feed would open empty.
   */
  fun opensTheFeed(detail: ClipDetail): Boolean = !detail.deletedOnComputer

  /**
   * An imported clip that came without its audio (web precedent): its listing names no mix audio among its files, so
   * it can be read but not listened to, and it is left out of the feed.
   */
  fun noAudio(detail: ClipDetail): Boolean = detail.summary.source.kind == SourceKind.IMPORT &&
    detail.artifacts.isNotEmpty() && detail.artifacts.none { it.role == ArtifactRole.AUDIO_MIX }

  /** Whether "Watch" plays: the study pack is on this phone, it has audio, and the feed still has its shorts. */
  fun playable(detail: ClipDetail): Boolean =
    detail.summary.availability == ClipAvailability.OnThisPhone && !noAudio(detail) && opensTheFeed(detail)

  /**
   * While the study pack comes: the audio's own percent when known, else the clip's ("Getting the audio… 40 %"). None
   * for a clip deleted on the computer, whose download stops for good.
   */
  fun audioPercent(detail: ClipDetail): Int? {
    if (detail.deletedOnComputer) return null
    val bringing = detail.summary.availability as? ClipAvailability.Bringing ?: return null
    val audio = detail.artifacts.firstOrNull { it.role == ArtifactRole.AUDIO_MIX }
    return when (audio?.state) {
      ArtifactLocalState.DOWNLOADING, ArtifactLocalState.PAUSED -> audio.percent ?: bringing.percent
      else -> bringing.percent
    }
  }

  /**
   * Nothing of the clip is stored on this phone: no verified file of its study pack and no video. The "On this phone"
   * block then says "Nothing of this clip is on this phone.", and only then does the Shorts tab of a clip deleted on
   * the computer say so too: a clip deleted while its study pack came may have its clip data here, sized in that block,
   * but never its shorts, since the corpus no longer indexes it.
   */
  fun nothingStored(detail: ClipDetail): Boolean = (detail.studyPackBytes ?: 0) <= 0 && (detail.videoBytes ?: 0) <= 0

  /**
   * The sentence of a Shorts tab that has no row, or null while it has rows or is still reading them: "The transcript
   * comes with the clip." (not on this phone yet) or "This clip has no shorts yet."; for a clip deleted on the computer,
   * which never gets them, "Nothing of this clip is on this phone." when the "On this phone" block says the same
   * ([nothingStored]), otherwise "This clip's shorts aren't on this phone.".
   */
  fun shortsNote(detail: ClipDetail?, shorts: ShortsState): ShortsNote? {
    val empty = shorts == ShortsState.NotHere || (shorts as? ShortsState.Ready)?.rows?.isEmpty() == true
    return when {
      !empty -> null
      detail?.deletedOnComputer == true -> if (nothingStored(detail)) ShortsNote.NOTHING_STORED else ShortsNote.SHORTS_NOT_HERE
      shorts == ShortsState.NotHere -> ShortsNote.COMES_WITH_CLIP
      else -> ShortsNote.NO_SHORTS_YET
    }
  }

  /** The clip is still being analyzed on the computer: the page shows its request and turns into the clip when ready. */
  fun processing(detail: ClipDetail): Boolean =
    detail.summary.availability == ClipAvailability.GettingReadyOnComputer

  /** The rows of the Shorts tab. */
  fun shortRows(shorts: List<ShortInfo>, data: ClipData?, reference: Reference, seen: Set<ShortId>, resume: ShortId?):
    List<ShortRowState> = shorts.sortedBy { it.ordinal }.map { short ->
    val spotlight = short.spotlight
    ShortRowState(
      short = short,
      changeName = spotlight?.let { changeName(reference, it.change) },
      family = spotlight?.let { reference.familyFor(it.change) },
      words = spotlight?.let { spot ->
        val word = data?.word(spot.word)?.text ?: return@let null
        val next = if (spot.crossesBoundary) data.nextWord(spot.word)?.let { data.word(it)?.text } else null
        listOfNotNull(word, next).joinToString(" ")
      },
      seen = short.id in seen,
      next = short.id == resume,
    )
  }

  /** "Changes in this clip", most frequent first, then by name. */
  fun changeRows(counts: Map<ChangeLabel, Int>, reference: Reference): List<ChangeRowState> = counts
    .filterValues { it > 0 }
    .map { (label, count) ->
      ChangeRowState(
        label = label,
        name = changeName(reference, label),
        family = reference.familyFor(label),
        advice = reference.practice[label]?.advice ?: Advice.UNDERSTAND,
        count = count,
      )
    }
    .sortedWith(compareByDescending<ChangeRowState> { it.count }.thenBy { it.name })

  /** A change's display name: the reference's label with a capital ("Flapping"), or the key in words. */
  fun changeName(reference: Reference, label: ChangeLabel): String {
    val name = reference.labels[label] ?: label.value.replace('_', ' ')
    return name.replaceFirstChar { if (it.isLowerCase()) it.titlecase(Locale.ROOT) else it.toString() }
  }

  /** The web's engine names (`jobInfo.ts` `engineLabel`). */
  fun engineLabel(engine: String?): String? = when (engine) {
    null, "" -> null
    "timit61" -> "TIMIT-61"
    "espeak", "wav2vec2" -> "espeak"
    else -> engine
  }

  /** A source link is opened only when it is a web address (never another scheme from the computer's listing). */
  fun openable(link: String?): Boolean {
    val lower = link?.trim()?.lowercase(Locale.ROOT) ?: return false
    return lower.startsWith("https://") || lower.startsWith("http://")
  }
}
