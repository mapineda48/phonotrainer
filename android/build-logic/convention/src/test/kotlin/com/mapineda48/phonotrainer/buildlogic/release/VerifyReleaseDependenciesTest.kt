package com.mapineda48.phonotrainer.buildlogic.release

import com.google.common.truth.Truth.assertThat
import java.io.File
import org.gradle.api.GradleException
import org.gradle.api.Project
import org.gradle.kotlin.dsl.dependencies
import org.gradle.kotlin.dsl.repositories
import org.gradle.testfixtures.ProjectBuilder
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * The task itself, on a real Gradle project resolving from a local Maven repository: a planted analytics SDK fails it
 * even when it arrives transitively, behind a library that looks harmless, and a clean classpath passes and is listed.
 */
class VerifyReleaseDependenciesTest {
  @get:Rule
  val temporary = TemporaryFolder()

  @Test
  fun aPlantedTransitiveAnalyticsSdkFailsTheTask() {
    val project = project(declared = "org.example:helper:1.0")

    val failure = assertThrows(GradleException::class.java) { project.check().verify() }

    assertThat(failure.message).contains("The runtimeClasspath holds 2 analytics, crash-reporting, advertising or cloud SDK(s)")
    assertThat(failure.message).contains(
      "`com.google.firebase:firebase-analytics:22.1.2` is a cloud service SDK (denylist entry com.google.firebase:*), " +
        "through org.example:helper:1.0",
    )
    assertThat(failure.message).contains(
      "`com.google.android.gms:play-services-measurement:22.1.2` is an analytics or attribution SDK " +
        "(denylist entry com.google.android.gms:play-services-measurement*), " +
        "through org.example:helper:1.0 -> com.google.firebase:firebase-analytics:22.1.2",
    )
  }

  @Test
  fun aClasspathThatDoesNotWhollyResolveFailsSayingWhatWasNotChecked() {
    val project = project(declared = "org.example:broken:1.0")

    val failure = assertThrows(GradleException::class.java) { project.check().verify() }

    assertThat(failure.message).contains(
      "Part of the runtimeClasspath did not resolve, so it could not be checked for analytics, crash-reporting, " +
        "advertising or cloud SDKs (X-AC1)",
    )
    assertThat(failure.message).contains("`org.example:gone:1.0`, through org.example:broken:1.0: ")
    assertThat(failure.message).doesNotContain("holds")
  }

  @Test
  fun aCleanClasspathPassesAndIsListed() {
    val project = project(declared = "org.example:clean:1.0")
    val task = project.check()

    task.verify()

    assertThat(task.result.get().asFile.readLines()).containsExactly(
      "No component of runtimeClasspath is on the denylist (${TrackingSdkDenylist.RULES.size} entries); " +
        "2 external modules checked:",
      "org.example:clean:1.0",
      "org.example:util:1.0",
    ).inOrder()
  }

  // -----------------------------------------------------------------------------------------------------------------

  private fun Project.check(): VerifyReleaseDependencies {
    val configuration = configurations.getByName("runtimeClasspath")
    return registerReleaseDependencyCheck("verifyReleaseDependencies", configuration).get()
  }

  /** A Java library that declares [declared], resolving from a Maven repository in a temporary folder. */
  private fun project(declared: String): Project {
    val repository = repository()
    val project = ProjectBuilder.builder().withProjectDir(temporary.newFolder("project")).build()
    project.pluginManager.apply("java-library")
    project.repositories { maven { url = repository.toURI() } }
    project.dependencies { "implementation"(declared) }
    return project
  }

  /**
   * helper -> firebase-analytics -> play-services-measurement (the planted chain), clean -> util (nothing to refuse),
   * and broken -> gone, which the repository does not have. Only POMs: resolving the graph reads metadata, never the
   * jars.
   */
  private fun repository(): File {
    val root = temporary.newFolder("maven")
    pom(root, "org.example", "helper", "1.0", "com.google.firebase:firebase-analytics:22.1.2")
    pom(root, "com.google.firebase", "firebase-analytics", "22.1.2", "com.google.android.gms:play-services-measurement:22.1.2")
    pom(root, "com.google.android.gms", "play-services-measurement", "22.1.2")
    pom(root, "org.example", "clean", "1.0", "org.example:util:1.0")
    pom(root, "org.example", "util", "1.0")
    pom(root, "org.example", "broken", "1.0", "org.example:gone:1.0")
    return root
  }

  private fun pom(root: File, group: String, module: String, version: String, vararg dependencies: String) {
    val directory = File(root, "${group.replace('.', '/')}/$module/$version").apply { mkdirs() }
    val declared = dependencies.joinToString("\n") { coordinates ->
      val (g, m, v) = coordinates.split(':')
      "<dependency><groupId>$g</groupId><artifactId>$m</artifactId><version>$v</version>" +
        "<scope>runtime</scope></dependency>"
    }
    File(directory, "$module-$version.pom").writeText(
      """
      <?xml version="1.0" encoding="UTF-8"?>
      <project xmlns="http://maven.apache.org/POM/4.0.0">
        <modelVersion>4.0.0</modelVersion>
        <groupId>$group</groupId>
        <artifactId>$module</artifactId>
        <version>$version</version>
        <packaging>pom</packaging>
        <dependencies>$declared</dependencies>
      </project>
      """.trimIndent(),
    )
  }
}
