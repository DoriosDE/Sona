package de.sona.ime

import android.content.Context

internal object Corrections {
    private const val ENABLED="correction"
    private const val PROMPT="correctionPrompt"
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

    /** Worker thread. Combines the error with the server's reason from Rust. */
    fun reason(message:String?,started:Boolean):String {
        val detail=if(!started)"" else try{Bridge.correctReport()}catch(_:Exception){""}catch(_:LinkageError){""}
        return detail.ifEmpty{when(message){
            "operation timed out"->"Zeitlimit von 10 Sekunden überschritten"
            "missing or invalid authorization","login"->"Anmeldung fehlt oder wurde abgelehnt"
            "secure credential storage unavailable, locked or invalid","storage"->"Schlüsselspeicher nicht lesbar"
            else->message ?: "unbekannt"
        }}
    }

}

/** Claude login is needed for cloud speech recognition or for the correction. */
internal val Context.claude get()=mode==Mode.CLOUD || prefs.getBoolean("correction",false)
