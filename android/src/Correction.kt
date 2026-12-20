package de.sona.ime

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

/** A model the account reported. `json` is the opaque record Rust needs for requests. */
internal class Model(val id:String,val name:String,val json:String)

/** Settings for the optional correction. Off by default, no default model. */
internal object Corrections {
    private const val ENABLED="correction"
    private const val MODEL="correctionModel"
    private const val CACHE="correctionModels"
    const val unavailable="selected model is no longer available"
    /** Reason of the last failed correction, in memory only. No dictation text. */
    @Volatile var lastProblem=""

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

    private fun parse(o:JSONObject)=Model(o.getString("id"),o.optString("display_name",o.getString("id")),o.toString())
    private fun list(json:String?):List<Model> = try {
        val a=JSONArray(json ?: "[]")
        (0 until a.length()).map{parse(a.getJSONObject(it))}
    } catch(_:Exception){emptyList()}

    fun model(c:Context):Model? = try {c.prefs.getString(MODEL,null)?.let{parse(JSONObject(it))}} catch(_:Exception){null}
    /** Only an explicit switch with a chosen model sends text to Claude. */
    fun enabled(c:Context)=c.prefs.getBoolean(ENABLED,false) && model(c)!=null
    fun cached(c:Context)=list(c.prefs.getString(CACHE,null))

    /** Worker thread only. Reloads the list; the caller falls back to `cached` without network. */
    fun refresh(c:Context):List<Model> {
        Account.restore(c)
        val json=Bridge.models()
        val models=list(json)
        c.prefs.edit().putString(CACHE,json).apply()
        return models
    }

    fun choose(c:Context,m:Model,enable:Boolean=true)=c.prefs.edit().putString(MODEL,m.json).apply {
        if(enable)putBoolean(ENABLED,true)
    }.apply()
    fun enable(c:Context)=c.prefs.edit().putBoolean(ENABLED,true).apply()
    /** After a vanished model the next switch-on opens the selection again. */
    fun disable(c:Context,forgetModel:Boolean=false)=c.prefs.edit().putBoolean(ENABLED,false).apply {
        if(forgetModel)remove(MODEL)
    }.apply()

    fun problem(message:String?)=when(message){
        "login","missing or invalid authorization"->"Bei Claude in der Sona-App anmelden"
        "storage","secure credential storage unavailable, locked or invalid"->"Schlüsselspeicher prüfen"
        "transport failed","operation timed out"->"Keine Verbindung"
        "server refused the request (HTTP 403)"->"Kein Zugriff auf Claude"
        "server refused the request (HTTP 429)"->"Limit erreicht · später versuchen"
        else->"Modelle nicht abrufbar"
    }
}

/** Claude login is needed for cloud speech recognition or for the correction. */
internal val Context.claude get()=mode==Mode.CLOUD || prefs.getBoolean("correction",false)
