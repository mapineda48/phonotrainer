package com.mapineda48.phonotrainer.buildlogic.release

import org.gradle.api.DefaultTask
import org.gradle.api.GradleException
import org.gradle.api.Project
import org.gradle.api.artifacts.Configuration
import org.gradle.api.artifacts.component.ModuleComponentIdentifier
import org.gradle.api.artifacts.result.ResolvedComponentResult
import org.gradle.api.artifacts.result.ResolvedDependencyResult
import org.gradle.api.file.RegularFileProperty
import org.gradle.api.provider.Property
import org.gradle.api.tasks.Input
import org.gradle.api.tasks.OutputFile
import org.gradle.api.tasks.TaskAction
import org.gradle.api.tasks.TaskProvider
import org.gradle.kotlin.dsl.register
import org.gradle.work.DisableCachingByDefault

/**
 * `verifyReleaseDependencies` (X-AC1, second half; part of `check`): fails when the release runtime classpath holds a
 * component of [TrackingSdkDenylist], naming each one and the chain of modules that brought it in. When it passes it
 * writes the list of external modules it checked.
 */
@DisableCachingByDefault(because = "Walking the resolved graph is quicker than storing its result")
abstract class VerifyReleaseDependencies : DefaultTask() {
  /** The resolved graph of the classpath (Gradle's configuration-cache-safe form of a resolution result). */
  @get:Input
  abstract val rootComponent: Property<ResolvedComponentResult>

  /** The configuration's name, for the messages. */
  @get:Input
  abstract val classpathName: Property<String>

  @get:OutputFile
  abstract val result: RegularFileProperty

  @TaskAction
  fun verify() {
    val components = externalModules(rootComponent.get())
    val problems = TrackingSdkDenylist.violations(components)
    if (problems.isNotEmpty()) {
      throw GradleException(
        "The ${classpathName.get()} holds ${problems.size} analytics, crash-reporting, advertising or cloud " +
          "SDK(s) (X-AC1; the app talks only to the paired computer):\n" + problems.joinToString("\n") { "  - $it" },
      )
    }
    result.get().asFile.apply {
      parentFile.mkdirs()
      writeText(
        buildString {
          append("No component of ${classpathName.get()} is on the denylist ")
          appendLine("(${TrackingSdkDenylist.RULES.size} entries); ${components.size} external modules checked:")
          components.map { it.coordinates }.sorted().forEach(::appendLine)
        },
      )
    }
  }

  companion object {
    /**
     * Every external module of the graph under [root], once, with the shortest chain of external modules that leads to
     * it from a declared dependency (breadth-first, so the chain names what a build file declares first).
     */
    fun externalModules(root: ResolvedComponentResult): List<TrackingSdkDenylist.Component> {
      val found = linkedMapOf<String, TrackingSdkDenylist.Component>()
      val seen = mutableSetOf(root.id.displayName)
      val queue = ArrayDeque(listOf(root to emptyList<String>()))
      while (queue.isNotEmpty()) {
        val (component, chain) = queue.removeFirst()
        for (dependency in component.dependencies) {
          // A constraint never brings a module in; the edge that does is a real dependency.
          if (dependency !is ResolvedDependencyResult || dependency.isConstraint) continue
          val selected = dependency.selected
          if (!seen.add(selected.id.displayName)) continue
          val id = selected.id
          val next = if (id is ModuleComponentIdentifier) {
            found[id.displayName] = TrackingSdkDenylist.Component(id.group, id.module, id.version, chain)
            chain + "${id.group}:${id.module}:${id.version}"
          } else {
            chain
          }
          queue.addLast(selected to next)
        }
      }
      return found.values.toList()
    }
  }
}

/** Registers [name] over [classpath] (a runtime classpath); the result goes to `build/reports/release/<name>.txt`. */
fun Project.registerReleaseDependencyCheck(
  name: String,
  classpath: Configuration,
): TaskProvider<VerifyReleaseDependencies> = tasks.register<VerifyReleaseDependencies>(name) {
  group = "verification"
  description = "Fails when the release runtime classpath holds an analytics, crash-reporting, advertising or " +
    "cloud SDK (X-AC1)."
  rootComponent.set(classpath.incoming.resolutionResult.rootComponent)
  classpathName.set(classpath.name)
  result.set(layout.buildDirectory.file("reports/release/$name.txt"))
}
