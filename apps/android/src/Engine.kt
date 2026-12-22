package de.sona.ime

import java.util.concurrent.Executors

/** The same thread owns the Rust engine for the setup screen and keyboard. */
internal object Engine {
    val worker = Executors.newSingleThreadExecutor()
    /** Times of the last inserted dictation, without any text. */
    @Volatile var lastTimes=""
}
