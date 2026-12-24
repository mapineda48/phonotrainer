package com.mapineda48.phonotrainer.buildlogic

import com.google.common.truth.Truth.assertThat
import org.junit.Test

class BaselineProfileBuildTypesTest {
  @Test
  fun theBuildsOwnBuildTypesStay() {
    listOf("debug", "release", "qa").forEach { assertThat(BaselineProfileBuildTypes.keeps(it)).isTrue() }
    assertThat(BaselineProfileBuildTypes.keeps(null)).isTrue()
  }

  @Test
  fun onlyTheTwoDerivedFromQaStay() {
    assertThat(BaselineProfileBuildTypes.keeps("nonMinifiedQa")).isTrue()
    assertThat(BaselineProfileBuildTypes.keeps("benchmarkQa")).isTrue()
    assertThat(BaselineProfileBuildTypes.keeps("nonMinifiedRelease")).isFalse()
    assertThat(BaselineProfileBuildTypes.keeps("benchmarkRelease")).isFalse()
  }

  @Test
  fun eachDerivedVariantRunsItsOwnPackage() {
    assertThat(BaselineProfileBuildTypes.testPackage("nonMinifiedQa")).isEqualTo("generator")
    assertThat(BaselineProfileBuildTypes.testPackage("benchmarkQa")).isEqualTo("benchmark")
    assertThat(BaselineProfileBuildTypes.testPackage("qa")).isNull()
  }

  @Test
  fun aBuildTypeNamedLikeAPrefixIsNotDerived() {
    assertThat(BaselineProfileBuildTypes.isDerived("benchmark")).isFalse()
    assertThat(BaselineProfileBuildTypes.isDerived("nonMinified")).isFalse()
    assertThat(BaselineProfileBuildTypes.isDerived("benchmarkQa")).isTrue()
  }
}
