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

/** Why an account cannot be used. [sentence] is the text key that names the account. */
internal enum class Fault(val key:String,private val sentence:String) {
    MISSING("account.none","account.missing"), EXPIRED("account.expired","account.was-expired");
    fun of(r:CloudProvider)=t(sentence,"name" to r.company)
}
/** Null while the account can be used. */
internal fun Context.fault(r:CloudProvider,signedIn:Boolean=saved(r))=when {
    !signedIn -> Fault.MISSING
    prefs.getBoolean(r.flag,false) -> Fault.EXPIRED
    else -> null
}

/** Accounts that the settings need but that cannot be used. */
internal fun Context.faults(faultOf:(CloudProvider)->Fault?={fault(it)})=
    CloudProvider.entries.filter{mode==it.mode || Corrections.uses(this,it)}.mapNotNull{r->faultOf(r)?.let{r to it}}
/** All [faults] in one short line, for example "OpenAI: Anmeldung fehlt", or null. */
internal fun Context.accessWarning(faultOf:(CloudProvider)->Fault?={fault(it)}):String? {
    val bad=faults(faultOf)
    if(bad.isEmpty())return null
    return names(bad.map{it.first})+": "+t((bad.map{it.second}.distinct().singleOrNull() ?: Fault.MISSING).key)
}
internal fun names(all:List<CloudProvider>)=all.map{it.company}.reduce{first,second->t("list.two","first" to first,"second" to second)}

/** What keeps the correction from being switched on, or null. */
internal fun Context.correctionBlock(faultOf:(CloudProvider)->Fault?={fault(it)}):String? {
    val provider=Corrections.provider(this)
    return when {
        CloudProvider.entries.all{faultOf(it)!=null} -> t("correction.needs-account")
        faultOf(provider)!=null || Corrections.modelName(this)==null -> t("correction.needs-model")
        else -> null
    }
}
