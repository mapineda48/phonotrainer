package com.mapineda48.phonotrainer.buildlogic

import androidx.baselineprofile.gradle.consumer.BaselineProfileConsumerExtension
import com.android.build.api.variant.ApplicationAndroidComponentsExtension
import org.gradle.api.Project
import org.gradle.kotlin.dsl.configure

/**
 * The build types the `androidx.baselineprofile` plugin derives from every build type that is not debuggable
 * (`nonMinified<Name>` and `benchmark<Name>`), and the two of them this build keeps: the ones derived from `qa`
 * (architecture 21.6). Those derived from `release` would generate and measure the same code a second time.
 */
internal object BaselineProfileBuildTypes {
  const val NON_MINIFIED_QA = "nonMinifiedQa"
  const val BENCHMARK_QA = "benchmarkQa"
  val FROM_QA = setOf(NON_MINIFIED_QA, BENCHMARK_QA)

  private val PREFIXES = listOf("nonMinified", "benchmark")

  /** True for a build type the plugin made (`nonMinifiedRelease`, `benchmarkQa`…), false for the build's own. */
  fun isDerived(buildType: String?): Boolean =
    buildType != null && PREFIXES.any { prefix -> buildType.startsWith(prefix) && buildType.length > prefix.length }

  /** Whether a variant of [buildType] stays: every build type of the build's own, and the two derived from `qa`. */
  fun keeps(buildType: String?): Boolean = !isDerived(buildType) || buildType in FROM_QA

  /** The producer's sub-package that a variant of [buildType] runs: the generator, or the benchmarks. */
  fun testPackage(buildType: String?): String? = when (buildType) {
    NON_MINIFIED_QA -> "generator"
    BENCHMARK_QA -> "benchmark"
    else -> null
  }
}

/** The black-box module that records the profile and runs the benchmarks (architecture 21.6). */
private const val PRODUCER = ":baselineprofile"

/** The application's release-like build type (architecture 21.6), the one the producer targets. */
private const val QA = "qa"

/**
 * The consumer side of the Baseline Profile in the application module (architecture 16.5, 21.6): the profile that
 * `:baselineprofile` records on the managed device is merged into `src/main/generated/baselineProfiles/` and
 * committed, so every build (release, `qa`) compiles it in and `androidx.profileinstaller` installs it on a sideloaded
 * APK. It is generated only on demand, `./gradlew :app:generateBaselineProfile` under the GMD lock, never by an
 * ordinary build.
 */
internal fun Project.configureBaselineProfileConsumer() {
  pluginManager.apply("androidx.baselineprofile")

  extensions.configure<BaselineProfileConsumerExtension> {
    saveInSrc = true
    mergeIntoMain = true
    automaticGenerationDuringBuild = false
    // Recorded once, on the qa variant's producer (nonMinifiedQa); merged into main, the profile serves release too.
    variants.create(QA) { from(project(PRODUCER)) }
    // nonMinifiedRelease and benchmarkRelease are disabled, and release has no producer, on purpose.
    warnings.disabledVariants = false
    warnings.variantHasNoBaselineProfileDependency = false
  }
  extensions.configure<ApplicationAndroidComponentsExtension> {
    beforeVariants { variant ->
      if (!BaselineProfileBuildTypes.keeps(variant.buildType)) variant.enable = false
    }
  }
}
