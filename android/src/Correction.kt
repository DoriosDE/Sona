package de.sona.ime

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

/** The accounts, in the order of every page. [mode] is the speech recognition that uses the same sign-in. */
internal enum class Reviser(val company:String,login:String,val mode:Mode){
    OPENAI("OpenAI","ChatGPT",Mode.OPENAI), ANTHROPIC("Anthropic","Claude",Mode.CLOUD);
    val plan="$company · $login-Subscription"
    /** Everything the account can be used for, whether chosen or not. */
    val features=listOf("Spracherkennung","Korrektur")
}

/** A named correction prompt. An empty [text] stands for the standard text from Rust. */
internal class Style(val id:Int,val name:String,val text:String)

internal object Corrections {
    private const val ENABLED="correction"
    private const val PROMPT="correctionPrompt"
    private const val NAME="correctionPromptName"
    private const val STYLES="correctionStyles"
    private const val STYLE="correctionStyle"
    private const val SEEDED="correctionStylesSeeded"
    private const val PROVIDER="correctionProvider"
    const val unavailable="selected model is no longer available"

    /** Always exists and falls back to the standard text. */
    const val STANDARD=0

    /**
     * Adds the deletable Caveman style once. Earlier versions knew only that prompt, so an adapted text and the
     * selection move along. Call before listening to the preferences.
     */
    @Synchronized fun seed(c:Context){
        val p=c.prefs
        if(p.getBoolean(SEEDED,false))return
        val more=styles(c).drop(1)
        val id=(more.maxOfOrNull{it.id} ?: STANDARD)+1
        val text=p.getString(PROMPT,null)?.ifBlank{null} ?: Bridge.cavemanPrompt()
        val edit=p.edit().putString(STYLES,json(listOf(Style(id,p.getString(NAME,null) ?: "Caveman",text))+more))
            .remove(PROMPT).remove(NAME).putBoolean(SEEDED,true)
        val used=p.contains(ENABLED) || p.contains(PROMPT)
        if(used && p.getInt(STYLE,STANDARD)==STANDARD)edit.putInt(STYLE,id)
        edit.apply()
    }
    fun styles(c:Context):List<Style> {
        val more=try {
            val all=JSONArray(c.prefs.getString(STYLES,null) ?: "[]")
            List(all.length()){all.getJSONObject(it).run{Style(getInt("id"),getString("name"),getString("text"))}}
        } catch(_:org.json.JSONException){emptyList()}
        val first=Style(STANDARD,c.prefs.getString(NAME,null) ?: "Standard",c.prefs.getString(PROMPT,null).orEmpty())
        return listOf(first)+more
    }
    fun style(c:Context):Style {
        val all=styles(c)
        return all.firstOrNull{it.id==c.prefs.getInt(STYLE,STANDARD)} ?: all.first()
    }
    fun useStyle(c:Context,id:Int)=c.prefs.edit().putInt(STYLE,id).apply()
    /** Replaces the style [id], or adds and selects a new one for null. */
    fun saveStyle(c:Context,id:Int?,name:String,text:String){
        val edit=c.prefs.edit()
        val more=styles(c).drop(1)
        if(id==STANDARD){
            edit.putString(NAME,name)
            if(text==Bridge.defaultPrompt())edit.remove(PROMPT) else edit.putString(PROMPT,text)
        } else if(id!=null)edit.putString(STYLES,json(more.map{if(it.id==id)Style(id,name,text) else it}))
        else {
            val next=(more.maxOfOrNull{it.id} ?: STANDARD)+1
            edit.putString(STYLES,json(more+Style(next,name,text))).putInt(STYLE,next)
        }
        edit.apply()
    }
    fun deleteStyle(c:Context,id:Int){
        val edit=c.prefs.edit().putString(STYLES,json(styles(c).drop(1).filter{it.id!=id}))
        if(style(c).id==id)edit.putInt(STYLE,STANDARD)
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

    fun uses(c:Context,r:Reviser)=enabled(c) && reviser(c)==r
    /** Full name, or null while no OpenAI model is chosen. */
    fun modelName(c:Context,r:Reviser=reviser(c))=
        if(r==Reviser.ANTHROPIC)"Claude Haiku 4.5" else OpenAi.modelName(c).ifEmpty{null}

    /** Worker thread. Only the selected provider receives the text, never the other one. */
    fun start(c:Context,r:Reviser,text:String,language:String){
        when(r){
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
