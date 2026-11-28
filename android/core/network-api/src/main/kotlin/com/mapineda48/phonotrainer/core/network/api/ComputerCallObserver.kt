package com.mapineda48.phonotrainer.core.network.api

import javax.inject.Qualifier

/**
 * Qualifies the one `okhttp3.EventListener.Factory` that the end-to-end test set gives the computer client
 * (architecture 5.2, 21.5). `:core:network` binds it as optional and adds the listener it makes to every call of every
 * client it derives, after the cleartext guard's own listener: it hears each connection the guard allowed and each
 * request sent on one, which is how the cross-area flows prove that only the fake computer's address is ever contacted
 * (spec X-AC1). No build of the app binds one. The listener's type is named here only in words, because this module
 * does not depend on OkHttp.
 */
@Qualifier
@MustBeDocumented
@Retention(AnnotationRetention.RUNTIME)
annotation class ComputerCallObserver
