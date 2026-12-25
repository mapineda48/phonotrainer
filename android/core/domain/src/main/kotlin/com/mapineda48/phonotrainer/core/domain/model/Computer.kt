package com.mapineda48.phonotrainer.core.domain.model

import com.mapineda48.phonotrainer.core.domain.model.remote.Capabilities
import java.time.Instant

/** Every connectivity state of spec 7.5, one subtype per row (architecture 3.4). */
sealed interface ComputerStatus {
  data object NotConnected : ComputerStatus

  data object Offline : ComputerStatus

  data object NotOnWifi : ComputerStatus

  data object Looking : ComputerStatus

  data object Checking : ComputerStatus

  data class Connected(
    val name: String,
    val analyzing: Int,
    val inLine: Int,
    val lowOnSpace: Boolean,
    /** Which way they talk (docs/phone-link.md 8); null for a pairing of the old application, which had one way. */
    val over: LinkWay? = null,
  ) : ComputerStatus

  /**
   * Paired, and no session: the phone cannot know why, because it is the computer that calls (docs/phone-link.md 8).
   * It says what to check: the application open there, the same Wi-Fi, or the cable.
   */
  data class Waiting(val name: String, val lastSeen: Instant?) : ComputerStatus

  data class NotReachable(
    val name: String,
    val lastSeen: Instant?,
    val addressMayHaveChanged: Boolean,
    val lastProbe: ProbeOutcome,
  ) : ComputerStatus

  data class DifferentComputer(val name: String) : ComputerStatus

  data object ConnectAgain : ComputerStatus

  data object ComputerTooOld : ComputerStatus

  data object AppTooOld : ComputerStatus
}
// "Syncing" is ComputerStatus.Connected combined with SyncState.Active (SyncController), never a separate claim.

// Work-plan Appendix A.1: computer, connection and pairing (WP-07, WP-13).

/** "The last probe in words" (spec 7.5). */
sealed interface ProbeOutcome {
  data object Ok : ProbeOutcome

  /** "No answer after 3 s". */
  data class NoAnswer(val afterS: Int) : ProbeOutcome

  data object Refused : ProbeOutcome

  data object NoRoute : ProbeOutcome

  data object Reset : ProbeOutcome

  /** Binding the socket failed with EPERM (architecture 5.1). */
  data object VpnBlocks : ProbeOutcome

  /** `phone_access` false, or `lan_forbidden`. */
  data object PhoneAccessOff : ProbeOutcome

  data object NotPhonoTrainer : ProbeOutcome

  /** DifferentComputer (architecture 5.3). */
  data object ProofFailed : ProbeOutcome
}

/** The ways a phone and its computer talk, in words: "by USB", "by Wi-Fi", "away" (docs/phone-link.md 8). */
enum class LinkWay { USB, WIFI, AWAY }

/** What the person said about synchronizing over USB with a computer (docs/phone-link.md 5.4). */
enum class UsbAnswer {
  /** Synchronize, without asking again. */
  YES,

  /** "Ask every time". */
  ASK_EVERY_TIME,

  /** Nothing yet, or the answer was taken back in Settings: the next time it calls over USB, the phone asks. */
  NOT_YET,
}

data class PairedComputer(
  val serverId: ServerId,
  val name: String,
  val deviceId: DeviceId,
  val deviceName: String,
  val libraryId: LibraryId,
  val pairedAt: Instant,
  val lastSeen: Instant?,
  val lastSync: Instant?,
  /** Null until a first session: a pairing says nothing of it. */
  val apiVersion: Int?,
  val capabilities: Capabilities?,
  val overUsb: UsbAnswer = UsbAnswer.NOT_YET,
  /**
   * It was paired with the old application, whose key crossed the network unencrypted, so it must not vouch for a new
   * one (docs/phone-link.md 3.6): the phone has to pair again.
   */
  val outdated: Boolean = false,
)

data class ConnectionDiagnostics(
  val address: HostPort?,
  val shortServerId: String?,
  val apiVersion: Int?,
  val lastProbe: ProbeOutcome?,
  val lastProbeAt: Instant?,
  val addressChangedAt: Instant?,
  val waitingRequests: Int,
  val requestsOnComputer: Int,
  val wantedDownloads: Int,
  val backgroundRestricted: Boolean,
  val decoders: List<DecoderInfo>,
  /**
   * "This phone on this Wi-Fi: {address}" (spec D-39): [NetworkSnapshot.ipv4] of the bound Wi-Fi or Ethernet; on
   * screen only, never in "Copy diagnostics" (architecture 20.3).
   */
  val phoneAddress: String? = null,
)

/** Where a pairing is (docs/phone-link.md 4.2). [Paired] and [Failed] are the last step. */
sealed interface PairingStep {
  /** The code was read and the phone listens: the computer has to call. */
  data object Listening : PairingStep

  /** The computer called: each proves to the other that it knows the code. */
  data object Checking : PairingStep

  /**
   * The computer has the code, and shows these six digits too: the person confirms there. [over] is the way it called;
   * over USB, confirming also answers [UsbQuestion], and the screen has to say so.
   *
   * With a typed code the phone [asksHere] as well, because whoever saw that code could have answered it in the place
   * of the computer: nothing is paired without a yes (`PairingRepository.answerDigits`).
   */
  data class Comparing(val digits: String, val over: LinkWay, val asksHere: Boolean) : PairingStep

  data class Paired(val computer: PairedComputer) : PairingStep

  /**
   * Nothing was kept: neither the computer nor the key that was made for it. [sameCodeMayServe]: trying again with the
   * same code makes sense; otherwise the computer has to show another.
   */
  data class Failed(val reason: PairingFailure, val sameCodeMayServe: Boolean) : PairingStep
}

/** Why a pairing did not end well, told apart by what the person can do about it. */
enum class PairingFailure {
  /** It is no pairing code of PhonoTrainer. Nothing was tried. */
  NOT_A_CODE,

  /** The computer that called and this phone do not have the same code. */
  WRONG_CODE,

  /** Another phone used it first, or this one already did: a code serves once. */
  CODE_USED,
  CODE_EXPIRED,

  /** The computer closed the code after several attempts. */
  TOO_MANY_TRIES,

  /** The person said no on the computer, or nothing in time. */
  NOT_CONFIRMED,

  /** The person said on the phone that the digits are not the same. */
  DIGITS_DIFFER,

  /** The person was asked on the phone and said nothing in time. */
  NOT_CONFIRMED_HERE,

  /** The computer that called is not the one whose screen showed the code. */
  ANOTHER_COMPUTER,

  /** No computer called: is the application open there, on the same Wi-Fi or connected with the cable? */
  NOTHING_CALLED,

  /** The connection was cut half-way. */
  CUT_OFF,

  /** One of the two applications is too old for the other. */
  INCOMPATIBLE,

  /** The computer could not finish. */
  COMPUTER_FAILED,

  /** This phone could not make its key, or store the computer. */
  PHONE_FAILED,
}

/**
 * "Synchronize with 'Study desk' over USB?" (docs/phone-link.md 5.4). [askEveryTime]: the person chose that option the
 * last time.
 */
data class UsbQuestion(val computer: String, val askEveryTime: Boolean)

// What the discovery of the old application gives. Nothing of the link uses these two; they go with it.

/** One computer that answered discovery or a typed address. [conflict]: another source used the same id or name. */
data class FoundComputer(
  val serverId: ServerId,
  val name: String,
  val address: HostPort,
  val apiVersion: Int,
  val phoneAccess: Boolean,
  val tooOld: Boolean,
  val conflict: Boolean,
)

sealed interface SearchState {
  data object Searching : SearchState

  data class Found(
    val computers: List<FoundComputer>,
    /** Null when none, two or more, or a conflict answered. */
    val preselected: FoundComputer?,
    /**
     * Two answers share a name, or one server id answers from two addresses: the D-39 note above the list
     * (architecture 6.1).
     */
    val conflict: Boolean = false,
  ) : SearchState

  data object NothingFound : SearchState

  data object NotOnWifi : SearchState
}

sealed interface ForgetResult {
  data object Forgotten : ForgetResult

  data class Failed(val error: AppError) : ForgetResult
}

enum class NetworkKind { NONE, MOBILE_ONLY, WIFI, ETHERNET }

data class NetworkSnapshot(
  val kind: NetworkKind,
  val networkHandle: Long?,
  val ipv4: String?,
  val prefixLength: Int?,
  val vpnActive: Boolean,
  val validated: Boolean,
)

/** One UDP answer to discovery (architecture 6.1). Not a data class: it holds a [ByteArray]. */
class Datagram(val bytes: ByteArray, val sourceHost: String, val sourcePort: Int)
