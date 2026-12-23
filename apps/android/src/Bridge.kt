package de.sona.ime

/** All operations are serialized by the Android worker, or by the JVM smoke test. */
internal object Bridge {
    init { System.loadLibrary("sona_android") }
    /** The texts as JSON. tags: preferred languages, separated by commas. */
    /** Also sets the language of reports, supplied instructions and the page after the OpenAI sign-in. */
    external fun texts(tags: String): String
    external fun start(model: String): String
    /** `store` is a [CredentialGuard.Handle], here and below. */
    external fun anthropicRestore(store: Any): String
    /** Empty without a sign-in, else the last expiry in Unix seconds or 0. */
    external fun anthropicStatus(store: Any): String
    external fun anthropicLoginStart(): String
    external fun anthropicLoginPending(): String
    external fun anthropicLoginCancel(): String
    external fun anthropicLoginFinish(code: ByteArray, store: Any): String
    external fun anthropicWarmUp(): String
    external fun anthropicStart(diagnostic:Boolean, locale:String): String
    external fun anthropicReport(): String
    external fun ready(): String
    external fun anthropicSignOut(store: Any): String
    external fun push(pcm: ShortArray, count: Int): String
    external fun end(commit: Boolean): String
    /** Supplied instructions in the language of [texts], the default for blank text. Own ones come back unchanged. */
    external fun prompt(text: String): String
    external fun cavemanPrompt(): String
    /** provider: "anthropic" or "openai". model: OpenAI slug, empty for Anthropic. */
    external fun correctStart(provider: String, model: String, settings: String, prompt: String, text: String, language: String): String
    external fun correctPoll(): String
    external fun correctCancel(): String
    external fun correctParameters(): String
    external fun correctReport(): String
    external fun openaiLoginStart(store: Any): String
    external fun openaiLoginPoll(): String
    external fun openaiLoginCancel(): String
    external fun openaiRestore(store: Any): String
    external fun openaiWarmUp(): String
    external fun openaiStart(locale: String): String
    external fun openaiVoiceFailure(): String
    external fun openaiSignedIn(store: Any): String
    /** "revoked", "unconfirmed" or empty without a sign-in. */
    external fun openaiSignOut(store: Any): String
    external fun openaiModels(): String
    external fun openaiReport(): String
}
