package de.sona.ime

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

internal enum class Reviser(val title:String,val badge:String){
    ANTHROPIC("Claude Haiku 4.5","Haiku 4.5"), OPENAI("OpenAI","OpenAI")
}

/** A named correction prompt. An empty [text] stands for the standard text from Rust. */
internal class Style(val id:Int,val name:String,val text:String)

internal object Corrections {
    private const val ENABLED="correction"
    private const val PROMPT="correctionPrompt"
    private const val NAME="correctionPromptName"
    private const val STYLES="correctionStyles"
    private const val STYLE="correctionStyle"
    private const val PROVIDER="correctionProvider"
    const val unavailable="selected model is no longer available"

    /** Always exists. Its text stays where the single prompt of earlier versions was saved. */
    const val CAVEMAN=0
    fun styles(c:Context):List<Style> {
        val more=try {
            val all=JSONArray(c.prefs.getString(STYLES,null) ?: "[]")
            List(all.length()){all.getJSONObject(it).run{Style(getInt("id"),getString("name"),getString("text"))}}
        } catch(_:org.json.JSONException){emptyList()}
        val first=Style(CAVEMAN,c.prefs.getString(NAME,null) ?: "Caveman",c.prefs.getString(PROMPT,null).orEmpty())
        return listOf(first)+more
    }
    fun style(c:Context):Style {
        val all=styles(c)
        return all.firstOrNull{it.id==c.prefs.getInt(STYLE,CAVEMAN)} ?: all.first()
    }
    fun useStyle(c:Context,id:Int)=c.prefs.edit().putInt(STYLE,id).apply()
    /** Replaces the style [id], or adds and selects a new one for null. */
    fun saveStyle(c:Context,id:Int?,name:String,text:String){
        val edit=c.prefs.edit()
        val more=styles(c).drop(1)
        if(id==CAVEMAN){
            edit.putString(NAME,name)
            if(text==Bridge.defaultPrompt())edit.remove(PROMPT) else edit.putString(PROMPT,text)
        } else if(id!=null)edit.putString(STYLES,json(more.map{if(it.id==id)Style(id,name,text) else it}))
        else {
            val next=(more.maxOfOrNull{it.id} ?: CAVEMAN)+1
            edit.putString(STYLES,json(more+Style(next,name,text))).putInt(STYLE,next)
        }
        edit.apply()
    }
    fun deleteStyle(c:Context,id:Int){
        val edit=c.prefs.edit().putString(STYLES,json(styles(c).drop(1).filter{it.id!=id}))
        if(style(c).id==id)edit.putInt(STYLE,CAVEMAN)
        edit.apply()
    }
    private fun json(all:List<Style>)=JSONArray(all.map{
        JSONObject().put("id",it.id).put("name",it.name).put("text",it.text)
    }).toString()
    private fun prompt(c:Context)=style(c).text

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
