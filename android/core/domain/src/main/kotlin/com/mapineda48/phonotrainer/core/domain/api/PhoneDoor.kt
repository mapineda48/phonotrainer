package com.mapineda48.phonotrainer.core.domain.api

import com.mapineda48.phonotrainer.core.domain.model.PhoneDoorState
import kotlinx.coroutines.flow.StateFlow

/** The phone's door as a screen shows it. Looking at it opens nothing: whoever synchronizes or pairs does. */
interface PhoneDoor {
  val state: StateFlow<PhoneDoorState>
}
