package de.sona.ime

import android.content.Context
import android.os.LocaleList
import org.json.JSONObject

/** In the order the user prefers them. Settings of single apps do not change them. */
private fun Context.systemLocales():LocaleList {
    val system=if(android.os.Build.VERSION.SDK_INT>=33)
        getSystemService(android.app.LocaleManager::class.java)?.systemLocales
    else null
    return system ?: android.content.res.Resources.getSystem().configuration.locales
}
/** The language for dictations. */
internal fun Context.systemLanguageTag():String {
    val locales=systemLocales()
    return if(locales.isEmpty) "" else locales[0].toLanguageTag()
}

/** Cannot come from the library that is missing. */
internal const val NO_LIBRARY="Native library missing"

/** What the app says, in the first known system language. The texts come from Rust, shared with the desktop app. */
internal object Texts {
    private var tags:String?=null
    @Volatile private var entries=emptyMap<String,String>()

    /** Every activity, service and input view calls this before it shows anything. */
    @Synchronized fun load(c:Context){
        val now=c.systemLocales().toLanguageTags()
        if(now==tags)return
        val all=JSONObject(try{Bridge.texts(now)}catch(_:LinkageError){return})
        entries=all.keys().asSequence().associateWith{all.getString(it)}
        tags=now
    }
    operator fun get(key:String)=entries[key] ?: key
}
/** An unknown key comes back unchanged, so that a mistake stays visible. */
internal fun t(key:String,vararg values:Pair<String,String>)=
    values.fold(Texts[key]){text,(name,value)->text.replace("{$name}",value)}
