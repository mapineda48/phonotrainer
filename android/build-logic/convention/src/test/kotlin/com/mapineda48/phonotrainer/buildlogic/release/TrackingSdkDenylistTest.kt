package com.mapineda48.phonotrainer.buildlogic.release

import com.google.common.truth.Truth.assertThat
import com.mapineda48.phonotrainer.buildlogic.release.TrackingSdkDenylist.Component
import org.junit.Test

/** The denylist of X-AC1's second half: what it refuses, what it lets through, and how it says so. */
class TrackingSdkDenylistTest {
  @Test
  fun theLibrariesTheAppShipsPass() {
    val shipped = listOf(
      Component("androidx.compose.ui", "ui", "1.10.0"),
      Component("androidx.media3", "media3-exoplayer", "1.11.1"),
      Component("com.squareup.okhttp3", "okhttp", "5.5.0"),
      Component("com.google.dagger", "hilt-android", "2.60.1"),
      Component("com.google.guava", "listenablefuture", "1.0"),
      Component("org.jetbrains.kotlinx", "kotlinx-serialization-json", "1.11.0"),
    )

    assertThat(TrackingSdkDenylist.violations(shipped)).isEmpty()
  }

  @Test
  fun everyKindOfTrackingSdkFails() {
    val planted = listOf(
      Component("com.google.firebase", "firebase-analytics", "22.1.2"),
      Component("com.google.firebase.crashlytics", "com.google.firebase.crashlytics.gradle.plugin", "3.0.2"),
      Component("com.google.android.gms", "play-services-measurement-api", "22.1.2"),
      Component("com.google.android.gms", "play-services-ads-lite", "23.6.0"),
      Component("com.crashlytics.sdk.android", "crashlytics", "2.10.1"),
      Component("io.sentry", "sentry-android", "8.0.0"),
      Component("com.bugsnag", "bugsnag-android", "6.10.0"),
      Component("com.amplitude", "analytics-android", "1.19.0"),
      Component("com.mixpanel.android", "mixpanel-android", "8.0.0"),
      Component("com.segment.analytics.kotlin", "android", "1.18.0"),
      Component("com.appsflyer", "af-android-sdk", "6.15.0"),
      Component("com.adjust.sdk", "adjust-android", "5.0.0"),
      Component("com.newrelic.agent.android", "android-agent", "7.6.0"),
      Component("io.opentelemetry", "opentelemetry-exporter-otlp", "1.44.0"),
      Component("com.amazonaws", "aws-android-sdk-core", "2.77.0"),
    )

    val problems = TrackingSdkDenylist.violations(planted)

    assertThat(problems).hasSize(planted.size)
    assertThat(problems).contains(
      "`io.sentry:sentry-android:8.0.0` is a crash or error reporting SDK (denylist entry io.sentry:*), declared directly",
    )
    assertThat(problems).contains(
      "`com.google.android.gms:play-services-measurement-api:22.1.2` is an analytics or attribution SDK " +
        "(denylist entry com.google.android.gms:play-services-measurement*), declared directly",
    )
    assertThat(problems).contains(
      "`io.opentelemetry:opentelemetry-exporter-otlp:1.44.0` is a telemetry export SDK " +
        "(denylist entry io.opentelemetry:opentelemetry-exporter*), declared directly",
    )
  }

  @Test
  fun playServicesLegacyMessagingAndTelemetryAndGoogleApiClientsFail() {
    val planted = listOf(
      Component("com.google.android.gms", "play-services-gcm", "17.0.0"),
      Component("com.google.android.gms", "play-services-iid", "17.0.0"),
      Component("com.google.android.gms", "play-services-clearcut", "17.0.0"),
      Component("com.google.android.gms", "play-services-phenotype", "17.0.0"),
      Component("com.google.api-client", "google-api-client-android", "2.7.0"),
      Component("com.google.apis", "google-api-services-drive", "v3-rev20241206-2.0.0"),
    )

    val problems = TrackingSdkDenylist.violations(planted)

    assertThat(problems).hasSize(planted.size)
    assertThat(problems).contains(
      "`com.google.android.gms:play-services-clearcut:17.0.0` is a telemetry export SDK " +
        "(denylist entry com.google.android.gms:play-services-clearcut*), declared directly",
    )
    assertThat(problems).contains(
      "`com.google.android.gms:play-services-iid:17.0.0` is a cloud service SDK " +
        "(denylist entry com.google.android.gms:play-services-iid*), declared directly",
    )
    // The other libraries of Play services still pass (play-services-basement, -tasks, -base).
    val tasks = Component("com.google.android.gms", "play-services-tasks", "18.2.0")
    assertThat(TrackingSdkDenylist.violations(listOf(tasks))).isEmpty()
  }

  @Test
  fun aGroupCoversItsSubgroupsButNotANameThatOnlyStartsTheSame() {
    val rules = TrackingSdkDenylist.RULES

    assertThat(TrackingSdkDenylist.violations(listOf(Component("io.sentry.android", "core", "1")), rules)).hasSize(1)
    assertThat(TrackingSdkDenylist.violations(listOf(Component("io.sentryx", "core", "1")), rules)).isEmpty()
    assertThat(TrackingSdkDenylist.violations(listOf(Component("com.google.firebaseui", "x", "1")), rules)).isEmpty()
  }

  @Test
  fun aModulePrefixRuleLeavesTheGroupsOtherLibrariesAlone() {
    val allowed = listOf(
      Component("com.google.android.gms", "play-services-basement", "18.5.0"),
      Component("io.opentelemetry", "opentelemetry-api", "1.44.0"),
    )

    assertThat(TrackingSdkDenylist.violations(allowed)).isEmpty()
  }

  @Test
  fun aTransitiveSdkNamesTheChainThatBroughtItIn() {
    val transitive = Component(
      "com.google.firebase", "firebase-analytics", "22.1.2",
      via = listOf("org.example:helper:1.0", "org.example:metrics:2.0"),
    )

    assertThat(TrackingSdkDenylist.violations(listOf(transitive))).containsExactly(
      "`com.google.firebase:firebase-analytics:22.1.2` is a cloud service SDK (denylist entry com.google.firebase:*), " +
        "through org.example:helper:1.0 -> org.example:metrics:2.0",
    )
  }
}
