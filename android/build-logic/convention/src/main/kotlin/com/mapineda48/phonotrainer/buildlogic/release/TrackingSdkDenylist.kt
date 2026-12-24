package com.mapineda48.phonotrainer.buildlogic.release

/**
 * The second half of X-AC1 (spec 13.1): the merged release dependency list holds no analytics, crash-reporting,
 * advertising or cloud SDK. The app is entirely local (spec 1.4, 11.2): it talks only to the paired computer, so no
 * library that reports to, or stores in, somebody else's servers may ship in it.
 *
 * A [Rule] names a Maven group and everything under it (`com.google.firebase` also covers
 * `com.google.firebase.crashlytics`), optionally narrowed to the modules whose name starts with a prefix (Google Play
 * services ship analytics and ordinary libraries under one group). Plain functions, so the tests need no Gradle.
 */
object TrackingSdkDenylist {
  /** Why a group is refused; the words appear in the failure. */
  enum class Kind(val words: String) {
    ANALYTICS("an analytics or attribution SDK"),
    CRASH("a crash or error reporting SDK"),
    ADVERTISING("an advertising SDK"),
    CLOUD("a cloud service SDK"),
    TELEMETRY("a telemetry export SDK"),
  }

  data class Rule(val group: String, val kind: Kind, val modulePrefix: String? = null) {
    fun matches(component: Component): Boolean =
      (component.group == group || component.group.startsWith("$group.")) &&
        (modulePrefix == null || component.module.startsWith(modulePrefix))

    override fun toString(): String = if (modulePrefix == null) "$group:*" else "$group:$modulePrefix*"
  }

  /** One external module of the resolved classpath, with the chain of modules that brought it in (outermost first). */
  data class Component(
    val group: String,
    val module: String,
    val version: String,
    val via: List<String> = emptyList(),
  ) {
    val coordinates: String get() = "$group:$module:$version"
  }

  val RULES: List<Rule> = listOf(
    // Google: Firebase (analytics, Crashlytics, messaging, databases) and its telemetry transport, and the parts of
    // Play services that measure, advertise or message through Google's servers.
    Rule("com.google.firebase", Kind.CLOUD),
    Rule("com.firebaseui", Kind.CLOUD),
    Rule("com.google.android.datatransport", Kind.TELEMETRY),
    Rule("com.google.android.gms", Kind.ANALYTICS, "play-services-analytics"),
    Rule("com.google.android.gms", Kind.ANALYTICS, "play-services-measurement"),
    Rule("com.google.android.gms", Kind.ANALYTICS, "play-services-tagmanager"),
    Rule("com.google.android.gms", Kind.ANALYTICS, "play-services-appset"),
    Rule("com.google.android.gms", Kind.ADVERTISING, "play-services-ads"),
    Rule("com.google.android.gms", Kind.CLOUD, "play-services-cloud-messaging"),
    // The legacy cloud messaging modules, and Google's logging and experiment telemetry.
    Rule("com.google.android.gms", Kind.CLOUD, "play-services-gcm"),
    Rule("com.google.android.gms", Kind.CLOUD, "play-services-iid"),
    Rule("com.google.android.gms", Kind.TELEMETRY, "play-services-clearcut"),
    Rule("com.google.android.gms", Kind.TELEMETRY, "play-services-phenotype"),
    Rule("com.google.android.ump", Kind.ADVERTISING),
    Rule("com.google.cloud", Kind.CLOUD),
    // Google's API clients (Drive, Sheets and the other google-api-services-* libraries).
    Rule("com.google.api-client", Kind.CLOUD),
    Rule("com.google.apis", Kind.CLOUD),
    // Crash and error reporting.
    Rule("com.crashlytics", Kind.CRASH),
    Rule("io.fabric", Kind.CRASH),
    Rule("io.sentry", Kind.CRASH),
    Rule("com.bugsnag", Kind.CRASH),
    Rule("ch.acra", Kind.CRASH),
    Rule("com.instabug", Kind.CRASH),
    Rule("com.rollbar", Kind.CRASH),
    Rule("com.raygun", Kind.CRASH),
    Rule("com.microsoft.appcenter", Kind.CRASH),
    Rule("io.embrace", Kind.CRASH),
    // Product analytics, attribution and session replay.
    Rule("com.amplitude", Kind.ANALYTICS),
    Rule("com.mixpanel", Kind.ANALYTICS),
    Rule("com.segment", Kind.ANALYTICS),
    Rule("com.appsflyer", Kind.ANALYTICS),
    Rule("com.adjust", Kind.ANALYTICS),
    Rule("io.branch", Kind.ANALYTICS),
    Rule("com.kochava", Kind.ANALYTICS),
    Rule("com.singular", Kind.ANALYTICS),
    Rule("com.flurry", Kind.ANALYTICS),
    Rule("com.posthog", Kind.ANALYTICS),
    Rule("com.heapanalytics", Kind.ANALYTICS),
    Rule("com.smartlook", Kind.ANALYTICS),
    Rule("com.uxcam", Kind.ANALYTICS),
    Rule("com.fullstory", Kind.ANALYTICS),
    Rule("com.yandex.android", Kind.ANALYTICS),
    Rule("io.appmetrica", Kind.ANALYTICS),
    Rule("com.facebook.android", Kind.ANALYTICS),
    Rule("com.optimizely", Kind.ANALYTICS),
    Rule("com.launchdarkly", Kind.CLOUD),
    Rule("com.onesignal", Kind.CLOUD),
    Rule("com.braze", Kind.CLOUD),
    Rule("com.appboy", Kind.CLOUD),
    // Application performance monitoring and telemetry export.
    Rule("com.newrelic", Kind.TELEMETRY),
    Rule("com.datadoghq", Kind.TELEMETRY),
    Rule("com.splunk", Kind.TELEMETRY),
    Rule("io.opentelemetry", Kind.TELEMETRY, "opentelemetry-exporter"),
    Rule("io.opentelemetry.android", Kind.TELEMETRY),
    // Advertising networks.
    Rule("com.applovin", Kind.ADVERTISING),
    Rule("com.unity3d.ads", Kind.ADVERTISING),
    Rule("com.ironsource", Kind.ADVERTISING),
    Rule("com.chartboost", Kind.ADVERTISING),
    Rule("com.vungle", Kind.ADVERTISING),
    Rule("com.inmobi", Kind.ADVERTISING),
    // Other vendors' cloud platforms.
    Rule("com.amazonaws", Kind.CLOUD),
    Rule("software.amazon.awssdk", Kind.CLOUD),
    Rule("aws.sdk.kotlin", Kind.CLOUD),
    Rule("com.azure", Kind.CLOUD),
    Rule("com.microsoft.azure", Kind.CLOUD),
    Rule("com.huawei.hms", Kind.CLOUD),
    Rule("com.huawei.agconnect", Kind.CLOUD),
  )

  /** One sentence per refused component, naming the rule and the chain that brought it in; empty when it passes. */
  fun violations(components: List<Component>, rules: List<Rule> = RULES): List<String> =
    components.sortedBy { it.coordinates }.mapNotNull { component ->
      val rule = rules.firstOrNull { it.matches(component) } ?: return@mapNotNull null
      val via = if (component.via.isEmpty()) "declared directly" else "through ${component.via.joinToString(" -> ")}"
      "`${component.coordinates}` is ${rule.kind.words} (denylist entry $rule), $via"
    }
}
