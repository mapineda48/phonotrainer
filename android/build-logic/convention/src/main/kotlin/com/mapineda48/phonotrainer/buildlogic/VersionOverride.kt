package com.mapineda48.phonotrainer.buildlogic

import com.android.build.api.artifact.SingleArtifact
import com.android.build.api.variant.ApplicationAndroidComponentsExtension
import com.mapineda48.phonotrainer.buildlogic.release.AppVersion
import com.mapineda48.phonotrainer.buildlogic.release.StageApk
import org.gradle.api.GradleException
import org.gradle.api.Project
import org.gradle.kotlin.dsl.configure
import org.gradle.kotlin.dsl.register

/**
 * Version N and N+1 for the update test (X-AC7; architecture 20.5), for the application module:
 * - `-Pphonotrainer.versionCode=<n>` and `-Pphonotrainer.versionName=<name>` replace `app/build.gradle.kts`'s values in
 *   every variant of that build (a value that cannot be one fails the configuration);
 * - `stageReleaseApk` and `stageQaApk` copy the variant's APK to `build/outputs/apk-versions/` under a name with its
 *   version, so the APKs of two runs sit side by side. The release APK is signed with the key of the ignored
 *   `keystore.properties` (or the file `-Pphonotrainer.keystoreProperties` names) and `qa` with the per-machine debug
 *   key, so both runs of one computer sign with the same key; `android/README.md` ("Version N and N+1") has the steps.
 */
internal fun Project.configureVersionOverride() {
  val code = providers.gradleProperty(AppVersion.VERSION_CODE_PROPERTY).orNull
    ?.let { AppVersion.versionCode(it).getOrElse { e -> throw GradleException(e.message!!) } }
  val name = providers.gradleProperty(AppVersion.VERSION_NAME_PROPERTY).orNull
    ?.let { AppVersion.versionName(it).getOrElse { e -> throw GradleException(e.message!!) } }
  val staged = layout.buildDirectory.dir("outputs/apk-versions")

  extensions.configure<ApplicationAndroidComponentsExtension> {
    onVariants { variant ->
      variant.outputs.forEach { output ->
        code?.let { output.versionCode.set(it) }
        name?.let { output.versionName.set(it) }
      }
      val buildType = variant.buildType ?: return@onVariants
      if (buildType !in STAGED_BUILD_TYPES) return@onVariants
      tasks.register<StageApk>("stage${variant.name.replaceFirstChar(Char::uppercaseChar)}Apk") {
        group = "build"
        description = "Copies the $buildType APK to build/outputs/apk-versions/ under a name with its version (X-AC7)."
        apkDirectory.set(variant.artifacts.get(SingleArtifact.APK))
        builtArtifactsLoader.set(variant.artifacts.getBuiltArtifactsLoader())
        this.buildType.set(buildType)
        destination.set(staged)
      }
    }
  }
}

/** The installable release-like builds: release (the test phone) and qa (emulators; `QA` of the application plugin). */
private val STAGED_BUILD_TYPES = setOf("release", "qa")
