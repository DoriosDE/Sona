package de.sona.ime

/** What recognizes the speech. The names are stored in the preferences. */
internal enum class SpeechMode(val title: String, val badge: String) {
    VOSK("Vosk","Vosk · offline"), ANTHROPIC("Anthropic","Anthropic · Cloud"),
    OPENAI("OpenAI","OpenAI · Cloud"), MOCK("Mock","Mock · Testmodus");
    companion object {
        /** Up to v0.3.4 Anthropic was stored as "CLOUD". */
        fun stored(name:String?)=if(name=="CLOUD")ANTHROPIC else entries.firstOrNull{it.name==name}
    }
}
