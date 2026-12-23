package de.sona.ime

/** What recognizes the speech. The names are stored in the preferences. */
internal enum class SpeechMode(val title: String) {
    VOSK("Vosk"), ANTHROPIC("Anthropic"), OPENAI("OpenAI"), MOCK("Mock");
    companion object {
        fun stored(name:String?)=entries.firstOrNull{it.name==name}
    }
}
