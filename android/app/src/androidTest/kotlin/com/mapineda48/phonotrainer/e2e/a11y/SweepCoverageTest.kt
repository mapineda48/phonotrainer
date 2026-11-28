package com.mapineda48.phonotrainer.e2e.a11y

import androidx.navigation3.runtime.NavKey
import com.google.common.truth.Truth.assertWithMessage
import com.mapineda48.phonotrainer.core.navigation.PhonoNavSerialization
import com.mapineda48.phonotrainer.core.navigation.Tab
import com.mapineda48.phonotrainer.core.navigation.rootKey
import kotlin.reflect.KClass
import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerializationStrategy
import kotlinx.serialization.modules.SerializersModuleCollector
import org.junit.Test

/**
 * The sweep visits every destination (work-plan WP-19, SC-12 "0 on every screen"): each navigation key the app
 * registers (`PhonoNavSerialization`, the one list every saved back stack uses) is named by a `@Sweeps` test of
 * [UnpairedSweepTest] or [SeededSweepTest], and so is every tab's root. A key added to `:core:navigation` without a
 * sweep fails here.
 */
class SweepCoverageTest {
  @Test
  fun everyNavigationKeyAndEveryTabIsSwept() {
    val registered = registeredKeys()
    assertWithMessage("navigation keys registered in PhonoNavSerialization").that(registered).isNotEmpty()
    val swept = SWEEPS.flatMap { it.methods.toList() }
      .mapNotNull { it.getAnnotation(Sweeps::class.java) }
      .flatMap { it.keys.toList() }
      .toSet()
    assertWithMessage("navigation keys no sweep test names").that(registered - swept).isEmpty()
    assertWithMessage("tab roots no sweep test names").that(Tab.entries.map { it.rootKey::class }.toSet() - swept).isEmpty()
  }

  /** Every subclass of [NavKey] registered in the app's serializers module. */
  @OptIn(ExperimentalSerializationApi::class)
  private fun registeredKeys(): Set<KClass<*>> {
    val keys = mutableSetOf<KClass<*>>()
    PhonoNavSerialization.module.dumpTo(
      object : SerializersModuleCollector {
        override fun <T : Any> contextual(kClass: KClass<T>, provider: (typeArgumentsSerializers: List<KSerializer<*>>) -> KSerializer<*>) =
          Unit

        override fun <Base : Any, Sub : Base> polymorphic(baseClass: KClass<Base>, actualClass: KClass<Sub>, actualSerializer: KSerializer<Sub>) {
          if (baseClass == NavKey::class) keys += actualClass
        }

        override fun <Base : Any> polymorphicDefaultSerializer(
          baseClass: KClass<Base>,
          defaultSerializerProvider: (value: Base) -> SerializationStrategy<Base>?,
        ) = Unit

        override fun <Base : Any> polymorphicDefaultDeserializer(
          baseClass: KClass<Base>,
          defaultDeserializerProvider: (className: String?) -> DeserializationStrategy<Base>?,
        ) = Unit
      },
    )
    return keys
  }

  private companion object {
    val SWEEPS = listOf(UnpairedSweepTest::class.java, SeededSweepTest::class.java)
  }
}
