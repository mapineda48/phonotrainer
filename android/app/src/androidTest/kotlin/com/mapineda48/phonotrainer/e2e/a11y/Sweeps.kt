package com.mapineda48.phonotrainer.e2e.a11y

import androidx.navigation3.runtime.NavKey
import kotlin.reflect.KClass

/**
 * Names the destinations (navigation keys of `:core:navigation`) a sweep test audits, so `SweepCoverageTest` can prove
 * that every key the app registers is swept (work-plan WP-19, SC-12).
 */
@Target(AnnotationTarget.FUNCTION)
@Retention(AnnotationRetention.RUNTIME)
annotation class Sweeps(vararg val keys: KClass<out NavKey>)
