package de.sona.ime

import android.content.Context

internal enum class Reviser(val title:String,val badge:String){
    ANTHROPIC("Claude Haiku 4.5","Haiku 4.5"), OPENAI("OpenAI · ChatGPT-Abo","OpenAI")
}

internal object Corrections {
    private const val ENABLED="correction"
    private const val PROMPT="correctionPrompt"
    private const val PROVIDER="correctionProvider"
    const val unavailable="selected model is no longer available"
    fun prompt(c:Context)=c.prefs.getString(PROMPT,null).orEmpty()
    fun savePrompt(c:Context,value:String){
        val edit=c.prefs.edit()
        if(value.isBlank() || value==Bridge.defaultPrompt()) edit.remove(PROMPT)
        else edit.putString(PROMPT,value)
        edit.apply()
    }
    fun enabled(c:Context)=c.prefs.getBoolean(ENABLED,false)
    fun enable(c:Context)=c.prefs.edit().putBoolean(ENABLED,true).apply()
    fun disable(c:Context)=c.prefs.edit().putBoolean(ENABLED,false).apply()
    @Volatile var lastReport=""

    fun reviser(c:Context)=Reviser.entries.firstOrNull{it.name==c.prefs.getString(PROVIDER,null)} ?: Reviser.ANTHROPIC
    fun choose(c:Context,r:Reviser)=c.prefs.edit().putString(PROVIDER,r.name).apply()

    fun usesOpenAi(c:Context)=enabled(c) && reviser(c)==Reviser.OPENAI

    /** Worker thread. Only the selected provider receives the text, never the other one. */
    fun start(c:Context,text:String,language:String){
        when(reviser(c)){
            Reviser.ANTHROPIC -> {
                Account.restore(c)
                Bridge.correctStart("anthropic","","",prompt(c),text,language)
            }
            Reviser.OPENAI -> {
                val model=OpenAi.model(c)
                check(model.isNotEmpty()){"model"}
                OpenAi.restore(c)
                Bridge.correctStart("openai",model,OpenAi.settings(c),prompt(c),text,language)
            }
        }
    }

    /** Worker thread. Combines the error with the server's reason from Rust. */
    fun reason(message:String?,started:Boolean):String {
        val detail=if(!started)"" else try{Bridge.correctReport()}catch(_:Exception){""}catch(_:LinkageError){""}
        return detail.ifEmpty{when(message){
            "operation timed out"->"Zeitlimit von 10 Sekunden überschritten"
            "missing or invalid authorization","login"->"Anmeldung fehlt oder wurde abgelehnt"
            "model"->"Kein OpenAI-Modell gewählt"
            "secure credential storage unavailable, locked or invalid","storage"->"Schlüsselspeicher nicht lesbar"
            else->message ?: "unbekannt"
        }}
    }

}

/** ChatGPT sign-in is needed for speech recognition or for the correction with OpenAI. */
internal val Context.chatgpt get()=mode==Mode.OPENAI || Corrections.reviser(this)==Reviser.OPENAI

/** Claude login is needed for cloud speech recognition or for the Claude correction. */
internal val Context.claude get()=mode==Mode.CLOUD ||
    (prefs.getBoolean("correction",false) && Corrections.reviser(this)==Reviser.ANTHROPIC)
