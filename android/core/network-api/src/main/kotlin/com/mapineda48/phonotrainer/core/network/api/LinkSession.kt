package com.mapineda48.phonotrainer.core.network.api

import com.mapineda48.phonotrainer.core.domain.model.DeviceId
import com.mapineda48.phonotrainer.core.domain.model.LibraryId
import com.mapineda48.phonotrainer.core.domain.model.ServerId
import com.mapineda48.phonotrainer.core.domain.model.remote.Capabilities
import kotlinx.coroutines.flow.StateFlow

/**
 * A computer as the link needs to know it: who it is, the key it must show, and the key this phone shows to it. The
 * domain's `PairedComputer` is the one the screens know.
 */
class LinkedComputer(val id: ServerId, val pin: KeyPin, val phone: PhoneIdentity)

/** What the computer says first in every session (docs/phone-link.md 3.3). */
data class LinkHello(
  val apiVersion: Int,
  val computerId: ServerId,
  val libraryId: LibraryId,
  /** This phone, as the computer knows it. */
  val deviceId: DeviceId,
  val name: String,
  /** How the computer reached the phone, for the screen and the rule about large files; null if this app is older. */
  val transport: TransportKind?,
  val capabilities: Capabilities,
)

enum class LinkState {
  /** Requests go through it. */
  OPEN,

  /** A better session took its place, or the computer takes no more requests on it: what is running may finish. */
  RETIRING,
  CLOSED,
}

/**
 * One encrypted conversation with the paired computer over one transport (docs/phone-link.md 3). It exists from the
 * moment both sides recognized each other and the computer said who it is. [state] only moves forward.
 */
interface LinkSession {
  val transport: TransportKind
  val hello: LinkHello
  val state: StateFlow<LinkState>

  /** Ends it now, with whatever is running. */
  fun close()
}

/** Why there is no session. The phone often cannot know more: a computer that refuses a phone only hangs up (3.1). */
enum class LinkFailure {
  /** The transport gave no stream. */
  NO_STREAM,

  /** The computer said nothing in time. */
  TIMED_OUT,

  /** The computer closed the connection without a word: it does not know this phone, or the stream was cut. */
  HUNG_UP,

  /** The other side does not speak the link: another version of TLS, no HTTP/2, or it did not ask who the phone is. */
  INCOMPATIBLE,

  /** The other side showed another key: it is not the paired computer. Nothing was said to it. */
  WRONG_KEY,

  /** The key is the paired computer's, but it goes by another id: its library was replaced. */
  WRONG_COMPUTER,

  /** The computer's owner removed this phone (3.6). */
  REVOKED,

  /** The computer answered with another error. */
  REFUSED,

  /** The computer's answer is not one this app understands. */
  MALFORMED,
}

/** What became of a new session (docs/phone-link.md 3.5). */
sealed interface LinkOffer {
  /** It is the current one. */
  data class Current(val session: LinkSession) : LinkOffer

  /** It was closed: there is a session over a better transport, and it answers. */
  data object Unneeded : LinkOffer

  data class Failed(val reason: LinkFailure) : LinkOffer
}

/**
 * The phone's side of "one session at a time" (docs/phone-link.md 3.5). A session over a better transport takes the
 * place of the current one, which may finish what it is doing for 10 s; one over the same transport replaces it at
 * once; one over a worse transport is kept only if the current one no longer answers.
 */
interface LinkSessions {
  /** The session requests go through now, or null. Never one that is retiring or closed for longer than a moment. */
  val current: StateFlow<LinkSession?>

  /** Opens a session with [computer] over a stream of [transport] and decides which one stays. */
  suspend fun connect(transport: LinkTransport, computer: LinkedComputer): LinkOffer

  /**
   * Returns once there has been no session for 15 s, counted from this call or from the end of the last session,
   * whichever is later: only then may the phone dial the remote way, which gives USB and Wi-Fi their turn first.
   */
  suspend fun awaitRemoteTurn()

  /** Ends the current session: the computer was forgotten, or its transport was switched off. */
  fun close()
}

/**
 * The session that may carry requests: [LinkSessions.current], unless it is over USB and the person has not agreed to
 * synchronize that way (docs/phone-link.md 5.4). The phone is the only side that makes requests, so whoever makes them
 * keeps the person's answer by asking here and not there.
 */
interface UsableLink {
  val session: StateFlow<LinkSession?>
}
