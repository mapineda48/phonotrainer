package com.mapineda48.phonotrainer.feature.connect

import com.mapineda48.phonotrainer.core.domain.model.ComputerStatus
import com.mapineda48.phonotrainer.core.domain.model.ConnectionDiagnostics
import com.mapineda48.phonotrainer.core.domain.model.DecoderInfo
import com.mapineda48.phonotrainer.core.domain.model.HostPort
import com.mapineda48.phonotrainer.core.domain.model.LinkWay
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure
import com.mapineda48.phonotrainer.core.domain.model.ProbeOutcome
import com.mapineda48.phonotrainer.core.navigation.ConnectMode
import java.time.Instant

/**
 * Sample states of both pages, for the previews and the screen tests. Names are invented; every address is a
 * documentation address (RFC 5737), never a real one.
 */
internal object ConnectSamples {
  val now: Instant = Instant.parse("2026-10-18T10:00:00Z")

  /** Sixteen characters that no computer made. */
  const val CODE = "ABCDEFGHIJKLMNOP"

  val firstRun = ConnectUiState(mode = ConnectMode.FIRST_RUN, phoneName = "Galaxy phone")

  val fromHome = firstRun.copy(mode = ConnectMode.FROM_HOME)

  val typed = fromHome.copy(code = CODE)

  val connectAgain = fromHome.copy(mode = ConnectMode.CONNECT_AGAIN, pairedName = "Study desk")

  /** The phone was paired with the old application (docs/phone-link.md 3.6). */
  val outdated = fromHome.copy(pairedName = "Study desk", outdated = true)

  val listening = typed.copy(stage = ConnectStage.Listening)

  val checking = typed.copy(stage = ConnectStage.Checking)

  val asked = typed.copy(stage = ConnectStage.Comparing("482913", LinkWay.WIFI, asksHere = true))

  val saidYes = typed.copy(stage = ConnectStage.Comparing("482913", LinkWay.WIFI, asksHere = true, saidYes = true))

  /** The code brought the computer's key, and the computer called over the cable. */
  val shownOverUsb = typed.copy(stage = ConnectStage.Comparing("482913", LinkWay.USB, asksHere = false))

  val connected = fromHome.copy(stage = ConnectStage.Connected("Study desk"))

  fun failed(reason: PairingFailure, sameCodeMayServe: Boolean = false): ConnectUiState =
    typed.copy(stage = ConnectStage.Failed(reason, sameCodeMayServe))

  val decoders = listOf(
    DecoderInfo("video/av01", 3840, 2160, 60.0, hardware = true),
    DecoderInfo("video/avc", 4096, 2176, 60.0, hardware = true),
    DecoderInfo("video/x-vnd.on2.vp9", 1920, 1080, null, hardware = false),
  )

  val diagnostics = ConnectionDiagnostics(
    address = HostPort("192.0.2.10", 8000),
    shortServerId = "a1b2c3d4",
    apiVersion = 6,
    lastProbe = ProbeOutcome.Ok,
    lastProbeAt = now.minusSeconds(10),
    addressChangedAt = null,
    waitingRequests = 2,
    requestsOnComputer = 1,
    wantedDownloads = 3,
    backgroundRestricted = false,
    decoders = decoders,
    phoneAddress = "192.0.2.20",
  )

  val detailsConnected = DetailsUiState(
    status = ComputerStatus.Connected("Study desk", analyzing = 0, inLine = 1, lowOnSpace = false),
    paired = true,
    diagnostics = diagnostics,
    decoders = decoders,
    now = now,
  )

  /** Paired, the computer answering without phone access for this network (F-02-AC12). */
  val detailsPhoneAccessOff = detailsConnected.copy(
    status = ComputerStatus.NotReachable("Study desk", now.minusSeconds(3_600), addressMayHaveChanged = false, ProbeOutcome.PhoneAccessOff),
    diagnostics = diagnostics.copy(lastProbe = ProbeOutcome.PhoneAccessOff, lastProbeAt = now.minusSeconds(120)),
  )

  /** Paired, nothing answered after a network change; the address changed earlier. */
  val detailsNoAnswer = detailsConnected.copy(
    status = ComputerStatus.NotReachable("Study desk", now.minusSeconds(10_800), addressMayHaveChanged = true, ProbeOutcome.NoAnswer(3)),
    diagnostics = diagnostics.copy(
      lastProbe = ProbeOutcome.NoAnswer(3),
      lastProbeAt = now.minusSeconds(60),
      addressChangedAt = now.minusSeconds(86_400),
      backgroundRestricted = true,
    ),
  )

  /** Paired over the link: the computer is the one that calls, so there is no address and no check to speak of. */
  val detailsWaiting = detailsConnected.copy(
    status = ComputerStatus.Waiting("Study desk", now.minusSeconds(10_800)),
    diagnostics = diagnostics.copy(address = null, lastProbe = null, lastProbeAt = null),
  )

  /** Never paired, not on Wi-Fi: little to say, the decoders still listed. */
  val detailsNotConnected = DetailsUiState(
    status = ComputerStatus.NotConnected,
    paired = false,
    diagnostics = DetailsUiState.EMPTY_DIAGNOSTICS,
    decoders = decoders,
    now = now,
  )

  val platform = PlatformInfo(appVersion = "1.0", androidRelease = "16", sdk = 36)
}
