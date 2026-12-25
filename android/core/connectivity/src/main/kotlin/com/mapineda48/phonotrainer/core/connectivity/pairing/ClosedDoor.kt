package com.mapineda48.phonotrainer.core.connectivity.pairing

import com.mapineda48.phonotrainer.core.network.api.IncomingCall
import com.mapineda48.phonotrainer.core.network.api.IncomingCalls
import com.mapineda48.phonotrainer.core.network.api.ProbeKey
import javax.inject.Inject
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow

/** Stands where the phone's real door goes (docs/phone-link.md 6.1, package A3) until it is written: nobody calls. */
class ClosedDoor @Inject constructor() : IncomingCalls {
  override fun listen(keys: List<ProbeKey>): Flow<IncomingCall> = flow { awaitCancellation() }
}
