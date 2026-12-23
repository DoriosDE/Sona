package de.sona.ime

import android.content.Context
import java.text.DateFormat
import java.util.Date

/** The Claude login. Rust owns its format, [KeystoreEntry] its place. Every Bridge call runs on [Engine.worker]. */
internal object AnthropicAccount {
    @Volatile var lastReport=""
    private val guard=CredentialGuard()
    private fun entry(c:Context)=KeystoreEntry(c,"voice.v1","de.sona.ime.voice.v1")

    fun complete(c:Context,code:ByteArray){
        check(Bridge.anthropicLoginPending().isNotEmpty()){"expired"}
        Bridge.anthropicLoginFinish(code,guard.candidate(entry(c)))
        c.noteAccess(CloudProvider.ANTHROPIC,null)
    }

    fun saved(c:Context)=entry(c).exists()
    fun signedIn(c:Context)=
        try{Bridge.anthropicStatus(guard.current(entry(c))).isNotEmpty()}catch(_:Exception){false}catch(_:LinkageError){false}

    fun status(c:Context):String {
        val state=Bridge.anthropicStatus(guard.current(entry(c)))
        if(state.isEmpty())return "Kein Zugang gespeichert"
        val expiry=state.toLong()
        return if(expiry>0) "OAuth gespeichert · Letzter Access-Token bis "+DateFormat.getDateTimeInstance().format(Date(expiry*1000))
            else "OAuth gespeichert · Noch nicht geprüft"
    }

    /** Does nothing if Rust already uses the saved sign-in. */
    fun restore(c:Context){
        check(saved(c)){"login"}
        Bridge.anthropicRestore(guard.current(entry(c)))
    }

    fun logout(c:Context){
        lastReport=""
        guard.invalidate()
        c.noteAccess(CloudProvider.ANTHROPIC,null)
        Bridge.anthropicSignOut(guard.current(entry(c)))
    }
}
