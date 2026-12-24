package com.mapineda48.phonotrainer.buildlogic.release

import org.gradle.api.DefaultTask
import org.gradle.api.GradleException
import org.gradle.api.Project
import org.gradle.api.artifacts.Configuration
import org.gradle.api.artifacts.component.ModuleComponentIdentifier
import org.gradle.api.artifacts.result.ResolvedComponentResult
import org.gradle.api.artifacts.result.ResolvedDependencyResult
import org.gradle.api.artifacts.result.UnresolvedDependencyResult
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
 * component of [TrackingSdkDenylist], naming each one and the chain of modules that brought it in, and when part of the
 * classpath did not resolve (an offline build, a dynamic version that cannot be found): what did not resolve was not
 * checked, so a pass always means the whole graph was. When it passes it writes the list of external modules it
 * checked.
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
    val graph = walk(rootComponent.get())
    val components = graph.modules
    val problems = TrackingSdkDenylist.violations(components)
    val failures = buildList {
      if (problems.isNotEmpty()) {
        add(
          "The ${classpathName.get()} holds ${problems.size} analytics, crash-reporting, advertising or cloud " +
            "SDK(s) (X-AC1; the app talks only to the paired computer):\n" + problems.joinToString("\n") { "  - $it" },
        )
      }
      // What did not resolve was not checked: a pass must mean that the whole graph was.
      if (graph.unresolved.isNotEmpty()) {
        add(
          "Part of the ${classpathName.get()} did not resolve, so it could not be checked for analytics, " +
            "crash-reporting, advertising or cloud SDKs (X-AC1):\n" + graph.unresolved.joinToString("\n") { "  - $it" },
        )
      }
    }
    if (failures.isNotEmpty()) throw GradleException(failures.joinToString("\n"))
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

  /**
   * The graph under a root: its external modules, and one line per dependency that did not resolve (what was asked
   * for, the chain that asked for it, and why it failed).
   */
  data class Graph(val modules: List<TrackingSdkDenylist.Component>, val unresolved: List<String>)

  companion object {
    /** The external modules of the graph under [root] (see [walk]). */
    fun externalModules(root: ResolvedComponentResult): List<TrackingSdkDenylist.Component> = walk(root).modules

    /**
     * Every external module of the graph under [root], once, with the shortest chain of external modules that leads to
     * it from a declared dependency (breadth-first, so the chain names what a build file declares first), and every
     * dependency that did not resolve.
     */
    fun walk(root: ResolvedComponentResult): Graph {
      val found = linkedMapOf<String, TrackingSdkDenylist.Component>()
      val unresolved = linkedSetOf<String>()
      val seen = mutableSetOf(root.id.displayName)
      val queue = ArrayDeque(listOf(root to emptyList<String>()))
      while (queue.isNotEmpty()) {
        val (component, chain) = queue.removeFirst()
        for (dependency in component.dependencies) {
          // A constraint never brings a module in; the edge that does is a real dependency.
          if (dependency.isConstraint) continue
          if (dependency is UnresolvedDependencyResult) {
            val via = if (chain.isEmpty()) "declared directly" else "through ${chain.joinToString(" -> ")}"
            val reason = dependency.failure.message?.lineSequence()?.firstOrNull()?.trim().orEmpty()
            unresolved += "`${dependency.requested.displayName}`, $via: ${reason.ifEmpty { "unresolved" }}"
            continue
          }
          if (dependency !is ResolvedDependencyResult) continue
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
      return Graph(found.values.toList(), unresolved.toList())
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
