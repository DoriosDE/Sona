package de.sona.ime

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.security.KeyStore
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

/**
 * Sign in with ChatGPT for correction and speech recognition (public Codex client, see docs/OPENAI_LOGIN.md).
 * Separate Keystore key and file from the Claude login. Every Bridge call runs on [Account.worker].
 */
internal object OpenAi {
    const val alias="de.sona.ime.openai.v1"
    private const val provider="AndroidKeyStore"
    /** Preferences of the former registered sign-in, removed on the first start. */
    private val LEGACY=arrayOf("openaiHost","openaiClient")
    private const val MODEL="openaiModel"
    private const val MODEL_NAME="openaiModelName"
    private const val SETTINGS="openaiModelSettings"
    /** Best balance of speed and result with the default prompt, measured in December 2026. */
    const val RECOMMENDED="gpt-6.1-terra"
    private var epoch=0L
    private var configured=false

    private fun file(c:Context)=AtomicFile(File(c.noBackupFilesDir,"openai.v1"))
    private fun AtomicFile.exists()=baseFile.exists() || File(baseFile.path+".bak").exists()
    private fun keys()=KeyStore.getInstance(provider).apply { load(null) }

    private fun key(create:Boolean):SecretKey {
        (keys().getKey(alias,null) as? SecretKey)?.let{return it}
        check(create){"storage"}
        val spec=KeyGenParameterSpec.Builder(alias,KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256).build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,provider).run {
            init(spec)
            generateKey()
        }
    }

    fun model(c:Context)=c.prefs.getString(MODEL,null).orEmpty()
    fun modelName(c:Context)=c.prefs.getString(MODEL_NAME,null).orEmpty().ifEmpty{model(c)}
    /** Request settings of the chosen model from Rust, opaque here. Empty before this build. */
    fun settings(c:Context)=c.prefs.getString(SETTINGS,null).orEmpty()
    fun selectModel(c:Context,model:Model)=
        c.prefs.edit().putString(MODEL,model.slug).putString(MODEL_NAME,model.name)
            .putString(SETTINGS,model.settings).apply()

    /**
     * Account JSON and refresh token, or null without a saved sign-in. A sign-in of the former
     * registered login (account with `client_id`) is deleted locally, without revoking it,
     * so the user signs in again.
     */
    private fun read(c:Context):Pair<String,ByteArray>? {
        if(LEGACY.any{c.prefs.contains(it)})c.prefs.edit().apply{LEGACY.forEach{remove(it)}}.apply()
        if(!file(c).exists())return null
        val plain=try{Envelope.open(file(c).readFully(),key(false),alias)}catch(_:Exception){error("storage")}
        val pair=try {Envelope.unpair(plain)} finally {plain.fill(0)}
        if(!pair.first.contains("\"client_id\""))return pair
        pair.second.fill(0)
        file(c).delete()
        return null
    }

    private fun write(c:Context,account:String,token:ByteArray){
        val plain=Envelope.pair(account,token)
        try {
            val blob=Envelope.seal(plain,key(true),alias)
            val target=file(c)
            val output=target.startWrite()
            try {output.write(blob);target.finishWrite(output)}
            catch(e:Exception){target.failWrite(output);throw e}
            val copy=Envelope.open(target.readFully(),key(false),alias)
            try {check(plain.contentEquals(copy)){"storage"}} finally {copy.fill(0)}
        } finally {plain.fill(0)}
    }

    /** Called from Rust on a Tokio worker. A sign-out or newer sign-in makes it stale. */
    class Rotation(private val context:Context,private val generation:Long){
        /** `login` is the account JSON after a sign-in or a changed account id, else empty. */
        fun save(login:String,token:ByteArray):Boolean = synchronized(OpenAi){
            try {
                if(generation!=epoch) false
                else {
                    val account=login.ifEmpty{read(context)?.let{(a,t)->t.fill(0);a} ?: error("storage")}
                    write(context,account,token)
                    true
                }
            } catch(_:Exception){false} finally {token.fill(0)}
        }
    }

    @Synchronized fun signedIn(c:Context)=try{read(c)?.let{(a,t)->t.fill(0);a.isNotEmpty()}==true}catch(_:Exception){false}

    @Synchronized fun status(c:Context):String {
        if(!signedIn(c))return "Nicht bei ChatGPT angemeldet"
        val model=modelName(c)
        return "Mit ChatGPT angemeldet · "+if(model.isEmpty())"Noch kein Korrekturmodell gewählt" else "Korrekturmodell $model"
    }

    @Synchronized fun restore(c:Context){
        if(configured)return
        val (account,token)=read(c) ?: error("login")
        try {
            check(account.isNotEmpty()){"login"}
            Bridge.openaiConfigure(account,token,Rotation(c.applicationContext,epoch))
            configured=true
        } finally {token.fill(0)}
    }

    /** Returns the authorization URL. A successful sign-in replaces the saved one. */
    @Synchronized fun startLogin(c:Context):String {
        epoch++
        configured=false
        return Bridge.openaiLoginStart(Rotation(c.applicationContext,epoch))
    }

    /** True once the sign-in finished. Account and refresh token were saved during the exchange. */
    @Synchronized fun pollLogin(c:Context):Boolean {
        if(Bridge.openaiLoginPoll().isEmpty())return false
        configured=true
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
    @Synchronized fun logout(c:Context):String {
        epoch++
        configured=false
        val saved=try{read(c)}catch(_:Exception){null}
        val revoked=saved?.let{(account,token)->
            try {
                if(account.isEmpty()) null
                else try{Bridge.openaiRevoke(token);true}catch(_:Exception){false}
            } finally {token.fill(0)}
        }
        Bridge.openaiForget()
        val ks=keys()
        if(ks.containsAlias(alias))ks.deleteEntry(alias)
        val f=file(c)
        f.delete()
        check(!ks.containsAlias(alias) && !f.exists()){"storage"}
        c.prefs.edit().remove(MODEL).remove(MODEL_NAME).remove(SETTINGS).apply()
        return when(revoked){
            true->"Von ChatGPT abgemeldet. Zugang widerrufen und gelöscht."
            false->"Lokal abgemeldet. OpenAI hat den Widerruf nicht bestätigt. Sona lässt sich auch in den ChatGPT-Einstellungen trennen."
            null->"Abgemeldet."
        }
    }
}
