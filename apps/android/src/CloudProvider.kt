package de.sona.ime

/** The accounts, in the order of every page. [mode] is the speech recognition that uses the same sign-in. */
internal enum class CloudProvider(val company:String,private val login:String,val mode:SpeechMode){
    OPENAI("OpenAI","ChatGPT",SpeechMode.OPENAI), ANTHROPIC("Anthropic","Claude",SpeechMode.ANTHROPIC);
    val plan get()=t("account.title","name" to company,"plan" to login)
    /** Everything the account can be used for, whether chosen or not. */
    val features get()=listOf(t("account.speech"),t("account.correction"))
}
