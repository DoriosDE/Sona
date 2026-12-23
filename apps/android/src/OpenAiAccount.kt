package de.sona.ime

import android.content.Context

/**
 * Sign in with ChatGPT for correction and speech recognition (public Codex client, see docs/OPENAI_LOGIN.md).
 * Rust owns the format of the login, [KeystoreEntry] its place. Every Bridge call runs on [Engine.worker].
 */
internal object OpenAiAccount {
    private const val MODEL="openaiModel"
    private const val MODEL_NAME="openaiModelName"
    private const val SETTINGS="openaiModelSettings"
    /** Best balance of speed and result with the default prompt, measured in December 2026. */
    const val RECOMMENDED="gpt-6.1-terra"
    private val guard=CredentialGuard()
    private fun entry(c:Context)=KeystoreEntry(c,"openai.v1","de.sona.ime.openai.v1")

    fun model(c:Context)=c.prefs.getString(MODEL,null).orEmpty()
    fun modelName(c:Context)=c.prefs.getString(MODEL_NAME,null).orEmpty().ifEmpty{model(c)}
    /** Request settings of the chosen model from Rust, opaque here. Empty before this build. */
    fun settings(c:Context)=c.prefs.getString(SETTINGS,null).orEmpty()
    fun selectModel(c:Context,model:Model)=
        c.prefs.edit().putString(MODEL,model.slug).putString(MODEL_NAME,model.name)
            .putString(SETTINGS,model.settings).apply()

    fun saved(c:Context)=entry(c).exists()
    fun signedIn(c:Context)=
        try{Bridge.openaiSignedIn(guard.current(entry(c))).isNotEmpty()}catch(_:Exception){false}catch(_:LinkageError){false}

    /** Does nothing if Rust already uses the saved sign-in. */
    fun restore(c:Context){
        check(saved(c)){"login"}
        Bridge.openaiRestore(guard.current(entry(c)))
    }

    /** Returns the authorization URL. A successful sign-in replaces the saved one. */
    fun startLogin(c:Context)=Bridge.openaiLoginStart(guard.candidate(entry(c)))

    /** True once the sign-in finished. Rust saved it during the exchange. */
    fun pollLogin(c:Context):Boolean {
        if(Bridge.openaiLoginPoll().isEmpty())return false
        c.noteAccess(CloudProvider.OPENAI,null)
        return true
    }

    fun cancelLogin(){Bridge.openaiLoginCancel()}

    class Model(val slug:String,val name:String,val settings:String)

    /** One line per model: slug, tab, display name, tab, settings. */
    fun models(c:Context):List<Model> {
        restore(c)
        return Bridge.openaiModels().lines().filter{it.isNotBlank()}.map{
            val p=it.split('\t',limit=3)
            Model(p[0],p.getOrElse(1){p[0]},p.getOrElse(2){""})
        }
    }

    /** Revokes at OpenAI if possible and always removes the local sign-in. */
    fun logout(c:Context):String {
        guard.invalidate()
        c.noteAccess(CloudProvider.OPENAI,null)
        val result=Bridge.openaiSignOut(guard.current(entry(c)))
        c.prefs.edit().remove(MODEL).remove(MODEL_NAME).remove(SETTINGS).apply()
        return when(result){
            "revoked"->"Von OpenAI abgemeldet. Zugang widerrufen und gelöscht."
            "unconfirmed"->"Lokal abgemeldet. OpenAI hat den Widerruf nicht bestätigt. Sona lässt sich auch in den ChatGPT-Einstellungen trennen."
            else->"Abgemeldet."
        }
    }
}
