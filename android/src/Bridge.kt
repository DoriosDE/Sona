package de.sona.ime

/** All operations are serialized by the Android worker, or by the JVM smoke test. */
internal object Bridge {
    init { System.loadLibrary("sona_ime") }
    external fun start(model: String): String
    external fun configure(client: String, token: ByteArray, rotation: Any?): String
    external fun loginStart(): String
    external fun loginClient(): String
    external fun loginCancel(): String
    external fun loginFinish(code: ByteArray, rotation: Any): String
    external fun cloudStart(diagnostic:Boolean, locale:String): String
    external fun takeReport(): String
    external fun ready(): String
    external fun forget(): String
    external fun push(pcm: ShortArray, count: Int): String
    external fun end(commit: Boolean): String
    external fun defaultPrompt(): String
    external fun correctStart(prompt: String, text: String, language: String): String
    external fun correctPoll(): String
    external fun correctCancel(): String
    external fun correctParameters(): String
    external fun correctReport(): String
}
