package com.mapineda48.phonotrainer.buildlogic

import com.android.build.api.artifact.SingleArtifact
import com.android.build.api.dsl.ApplicationExtension
import com.android.build.api.variant.ApplicationAndroidComponentsExtension
import com.mapineda48.phonotrainer.buildlogic.release.ApkChecks
import com.mapineda48.phonotrainer.buildlogic.release.VerifyReleaseApk
import com.mapineda48.phonotrainer.buildlogic.release.registerReleaseDependencyCheck
import org.gradle.api.Project
import org.gradle.kotlin.dsl.configure
import org.gradle.kotlin.dsl.getByType
import org.gradle.kotlin.dsl.register

/**
 * The checks of the release build (work-plan WP-19), for the application module:
 * - `verifyReleaseDependencies`, part of `check`: no analytics, crash-reporting, advertising or cloud SDK on the
 *   release runtime classpath (X-AC1). It only resolves the graph, which the licence report resolves anyway.
 * - `verifyReleaseApk`, which finalizes `assembleRelease`: the release APK's size with `apkanalyzer` against NFR-03,
 *   and its 16 KB alignment (`zipalign -c -P 16 -v 4` and the native libraries' segments). It needs the R8 build, so it
 *   stays out of `check`, which every work package runs after each change; every gate that builds the release APK
 *   (definition of done item 3, `make android-check`, CI's build job, the integrator's merges) checks it with no
 *   further command.
 */
internal fun Project.configureReleaseChecks() {
  val android = extensions.getByType<ApplicationExtension>()
  extensions.configure<ApplicationAndroidComponentsExtension> {
    val sdk = sdkComponents.sdkDirectory
    onVariants(selector().withBuildType(RELEASE)) { variant ->
      registerReleaseDependencyCheck(DEPENDENCY_CHECK, variant.runtimeConfiguration)
      tasks.register<VerifyReleaseApk>(APK_CHECK) {
        group = "verification"
        description = "Measures the release APK with apkanalyzer (NFR-03) and checks its 16 KB alignment."
        apkDirectory.set(variant.artifacts.get(SingleArtifact.APK))
        builtArtifactsLoader.set(variant.artifacts.getBuiltArtifactsLoader())
        sdkDirectory.set(sdk)
        buildToolsVersion.set(android.buildToolsVersion)
        maxBytes.set(ApkChecks.MAX_INSTALL_BYTES)
        report.set(layout.buildDirectory.file("reports/release/$APK_CHECK.txt"))
      }
    }
  }
  tasks.named("check") { dependsOn(DEPENDENCY_CHECK) }
  tasks.named { it == "assembleRelease" }.configureEach { finalizedBy(APK_CHECK) }
}

private const val RELEASE = "release"
private const val DEPENDENCY_CHECK = "verifyReleaseDependencies"
private const val APK_CHECK = "verifyReleaseApk"
