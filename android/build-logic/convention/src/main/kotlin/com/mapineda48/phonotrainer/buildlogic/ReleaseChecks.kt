package com.mapineda48.phonotrainer.buildlogic

import com.android.build.api.variant.ApplicationAndroidComponentsExtension
import com.mapineda48.phonotrainer.buildlogic.release.registerReleaseDependencyCheck
import org.gradle.api.Project
import org.gradle.kotlin.dsl.configure

/**
 * The checks of the release build (work-plan WP-19), for the application module:
 * - `verifyReleaseDependencies`, part of `check`: no analytics, crash-reporting, advertising or cloud SDK on the
 *   release runtime classpath (X-AC1). It only resolves the graph, which the licence report resolves anyway.
 */
internal fun Project.configureReleaseChecks() {
  extensions.configure<ApplicationAndroidComponentsExtension> {
    onVariants(selector().withBuildType(RELEASE)) { variant ->
      registerReleaseDependencyCheck(DEPENDENCY_CHECK, variant.runtimeConfiguration)
    }
  }
  tasks.named("check") { dependsOn(DEPENDENCY_CHECK) }
}

private const val RELEASE = "release"
private const val DEPENDENCY_CHECK = "verifyReleaseDependencies"
