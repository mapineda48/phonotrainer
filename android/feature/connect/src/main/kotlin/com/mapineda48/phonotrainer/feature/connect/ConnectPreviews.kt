package com.mapineda48.phonotrainer.feature.connect

import androidx.compose.runtime.Composable
import androidx.compose.ui.tooling.preview.PreviewLightDark
import com.mapineda48.phonotrainer.core.designsystem.component.PhonoPreviewSurface
import com.mapineda48.phonotrainer.core.domain.model.PairingFailure

// Previews of every state of Connect and Connection details (work-plan 2.5 item 7), light and dark.

@PreviewLightDark
@Composable
private fun ConnectFirstRunPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.firstRun, ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectTypedPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.typed, ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectOutdatedPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.outdated, ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectListeningPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.listening, ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectCheckingPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.checking, ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectAskedPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.asked, ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectSaidYesPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.saidYes, ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectShownOverUsbPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.shownOverUsb, ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectConnectedPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.connected, ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectNothingCalledPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.failed(PairingFailure.NOTHING_CALLED, sameCodeMayServe = true), ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectDigitsDifferPreview() {
  PhonoPreviewSurface { ConnectScreen(ConnectSamples.failed(PairingFailure.DIGITS_DIFFER), ConnectActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectionDetailsConnectedPreview() {
  PhonoPreviewSurface { ConnectionDetailsScreen(ConnectSamples.detailsConnected, ConnectSamples.platform, DetailsActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectionDetailsPhoneAccessOffPreview() {
  PhonoPreviewSurface { ConnectionDetailsScreen(ConnectSamples.detailsPhoneAccessOff, ConnectSamples.platform, DetailsActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectionDetailsNoAnswerPreview() {
  PhonoPreviewSurface { ConnectionDetailsScreen(ConnectSamples.detailsNoAnswer, ConnectSamples.platform, DetailsActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectionDetailsNotConnectedPreview() {
  PhonoPreviewSurface { ConnectionDetailsScreen(ConnectSamples.detailsNotConnected, ConnectSamples.platform, DetailsActions()) }
}

@PreviewLightDark
@Composable
private fun ConnectionDetailsWaitingPreview() {
  PhonoPreviewSurface { ConnectionDetailsScreen(ConnectSamples.detailsWaiting, ConnectSamples.platform, DetailsActions()) }
}
