package de.sona.ime

/** The accounts, in the order of every page. [mode] is the speech recognition that uses the same sign-in. */
internal enum class CloudProvider(val company:String,login:String,val mode:SpeechMode){
    OPENAI("OpenAI","ChatGPT",SpeechMode.OPENAI), ANTHROPIC("Anthropic","Claude",SpeechMode.ANTHROPIC);
    val plan="$company · $login-Subscription"
    /** Everything the account can be used for, whether chosen or not. */
    val features=listOf("Spracherkennung","Korrektur")
}
