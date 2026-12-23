package de.sona.ime

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

/** A named correction prompt. An empty [text] stands for the standard text from Rust. */
internal class CorrectionStyle(val id:Int,val name:String,val text:String)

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
        val edit=p.edit().putString(STYLES,json(listOf(CorrectionStyle(id,p.getString(NAME,null) ?: "Caveman",text))+more))
            .remove(PROMPT).remove(NAME).putBoolean(SEEDED,true)
        val used=p.contains(ENABLED) || p.contains(PROMPT)
        if(used && p.getInt(STYLE,STANDARD)==STANDARD)edit.putInt(STYLE,id)
        edit.apply()
    }
    /** The standard instruction in the current language. */
    fun standardText()=shown("")
    private fun shown(text:String)=try{Bridge.prompt(text)}catch(_:LinkageError){text}
    fun styles(c:Context):List<CorrectionStyle> {
        val more=try {
            val all=JSONArray(c.prefs.getString(STYLES,null) ?: "[]")
            List(all.length()){all.getJSONObject(it).run{CorrectionStyle(getInt("id"),getString("name"),shown(getString("text")))}}
        } catch(_:org.json.JSONException){emptyList()}
        val first=CorrectionStyle(STANDARD,c.prefs.getString(NAME,null) ?: "Standard",shown(c.prefs.getString(PROMPT,null).orEmpty()))
        return listOf(first)+more
    }
    fun style(c:Context):CorrectionStyle {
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
            if(text==standardText())edit.remove(PROMPT) else edit.putString(PROMPT,text)
        } else if(id!=null)edit.putString(STYLES,json(more.map{if(it.id==id)CorrectionStyle(id,name,text) else it}))
        else {
            val next=(more.maxOfOrNull{it.id} ?: STANDARD)+1
            edit.putString(STYLES,json(more+CorrectionStyle(next,name,text))).putInt(STYLE,next)
        }
        edit.apply()
    }
    fun deleteStyle(c:Context,id:Int){
        val edit=c.prefs.edit().putString(STYLES,json(styles(c).drop(1).filter{it.id!=id}))
        if(style(c).id==id)edit.putInt(STYLE,STANDARD)
        edit.apply()
    }
    private fun json(all:List<CorrectionStyle>)=JSONArray(all.map{
        JSONObject().put("id",it.id).put("name",it.name).put("text",it.text)
    }).toString()
    private fun prompt(c:Context)=style(c).text

    fun enabled(c:Context)=c.prefs.getBoolean(ENABLED,false)
    fun enable(c:Context)=c.prefs.edit().putBoolean(ENABLED,true).apply()
    fun disable(c:Context)=c.prefs.edit().putBoolean(ENABLED,false).apply()
    @Volatile var lastReport=""

    fun provider(c:Context)=CloudProvider.entries.firstOrNull{it.name==c.prefs.getString(PROVIDER,null)} ?: CloudProvider.ANTHROPIC
    fun choose(c:Context,r:CloudProvider)=c.prefs.edit().putString(PROVIDER,r.name).apply()

    fun uses(c:Context,r:CloudProvider)=enabled(c) && provider(c)==r
    /** Full name, or null while no OpenAI model is chosen. */
    fun modelName(c:Context,r:CloudProvider=provider(c))=
        if(r==CloudProvider.ANTHROPIC)"Claude Haiku 4.5" else OpenAiAccount.modelName(c).ifEmpty{null}

    /** Worker thread. Only the selected provider receives the text, never the other one. */
    fun start(c:Context,r:CloudProvider,text:String,language:String){
        when(r){
            CloudProvider.ANTHROPIC -> {
                AnthropicAccount.restore(c)
                Bridge.correctStart("anthropic","","",prompt(c),text,language)
            }
            CloudProvider.OPENAI -> {
                val model=OpenAiAccount.model(c)
                check(model.isNotEmpty()){"model"}
                OpenAiAccount.restore(c)
                Bridge.correctStart("openai",model,OpenAiAccount.settings(c),prompt(c),text,language)
            }
        }
    }

    /** Why the keyboard inserted the original. */
    fun reason(message:String)=t(when(message){
        "operation timed out"->"error.timeout"
        "login",DENIED,"server refused the request (HTTP 401)","server refused the request (HTTP 403)"->"error.login"
        "server refused the request (HTTP 429)"->"error.quota"
        "transport failed"->"error.network"
        "storage","secure credential storage unavailable, locked or invalid"->"error.storage"
        "model"->"correction.no-model"
        unavailable->"error.correction-model"
        else->"overlay.correction-failed"
    })
    /** Worker thread. The server's reason from Rust, or else the error itself. For the diagnostics page. */
    fun detail(message:String,started:Boolean):String {
        val report=if(!started)"" else try{Bridge.correctReport()}catch(_:Exception){""}catch(_:LinkageError){""}
        return report.ifEmpty{message}
    }
}
