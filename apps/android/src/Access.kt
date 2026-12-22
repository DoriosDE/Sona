package de.sona.ime

import android.content.Context

/** What the bridge reports when a provider refuses the access. A missing sign-in is "login" instead. */
internal const val DENIED="missing or invalid authorization"

/** The account that [mode] needs, or null. */
internal fun account(mode:SpeechMode)=CloudProvider.entries.firstOrNull{it.mode==mode}

private val CloudProvider.flag get()="rejected"+name

/**
 * Remembers whether the provider refused the saved sign-in. Call with the error of a request that used the
 * saved access, or with null after a success. Other errors, such as a lost connection, change nothing.
 */
internal fun Context.noteAccess(r:CloudProvider,error:String?){
    val refused=error==DENIED
    if((refused || error==null) && prefs.getBoolean(r.flag,false)!=refused)
        prefs.edit().putBoolean(r.flag,refused).apply()
}

/** Cheap enough for the main thread. An unreadable file only shows up on use. */
internal fun Context.saved(r:CloudProvider)=if(r==CloudProvider.OPENAI)OpenAiAccount.saved(this) else AnthropicAccount.saved(this)

/** Why the account cannot be used, or null. */
internal fun Context.fault(r:CloudProvider,signedIn:Boolean=saved(r))=when {
    !signedIn -> "Anmeldung fehlt"
    prefs.getBoolean(r.flag,false) -> "Anmeldung abgelaufen"
    else -> null
}

/** Accounts that the settings need but that cannot be used, for example "OpenAI: Anmeldung fehlt". */
internal fun Context.accessWarning(faultOf:(CloudProvider)->String?={fault(it)}):String? {
    val bad=CloudProvider.entries.filter{mode==it.mode || Corrections.uses(this,it)}
        .mapNotNull{r->faultOf(r)?.let{r.company to it}}
    if(bad.isEmpty())return null
    return bad.joinToString(" und "){it.first}+": "+(bad.map{it.second}.distinct().singleOrNull() ?: "Anmeldung fehlt")
}

/** What keeps the correction from being switched on, or null. */
internal fun Context.correctionBlock(faultOf:(CloudProvider)->String?={fault(it)}):String? {
    val provider=Corrections.provider(this)
    return when {
        CloudProvider.entries.all{faultOf(it)!=null} -> "Dafür ist eine Anmeldung nötig."
        faultOf(provider)!=null || Corrections.modelName(this)==null -> "Wähle zuerst ein Modell."
        else -> null
    }
}
