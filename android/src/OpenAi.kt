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
 * Sign in with ChatGPT for the correction. Separate Keystore key and file from the Claude login.
 * The installation id lives in the preferences and survives sign-out.
 * Every Bridge call runs on [Account.worker].
 */
internal object OpenAi {
    const val alias="de.sona.ime.openai.v1"
    private const val provider="AndroidKeyStore"
    private const val HOST="openaiHost"
    private const val MODEL="openaiModel"
    private const val MODEL_NAME="openaiModelName"
    /** Client id of a registration whose first sign-in did not finish. Not secret. */
    private const val PENDING="openaiClient"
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
    fun selectModel(c:Context,slug:String,name:String)=
        c.prefs.edit().putString(MODEL,slug).putString(MODEL_NAME,name).apply()

    /** Created once per installation and kept. */
    @Synchronized fun hostId(c:Context):String {
        c.prefs.getString(HOST,null)?.let{return it}
        val id=Bridge.openaiHostId()
        check(c.prefs.edit().putString(HOST,id).commit()){"storage"}
        return id
    }

    /** Account JSON (possibly empty) and refresh token, or null without a saved sign-in. */
    private fun read(c:Context):Pair<String,ByteArray>? {
        if(!file(c).exists())return null
        val plain=try{Envelope.open(file(c).readFully(),key(false),alias)}catch(_:Exception){error("storage")}
        try {return Envelope.unpair(plain)} finally {plain.fill(0)}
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
        fun save(token:ByteArray):Boolean = synchronized(OpenAi){
            try {
                if(generation!=epoch) false
                else {
                    val account=read(context)?.let{(a,t)->t.fill(0);a}.orEmpty()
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
        return "Mit ChatGPT angemeldet · "+if(model.isEmpty())"Noch kein Modell gewählt" else "Modell $model"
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

    /** Returns the authorization URL. A returning sign-in must be the same account. */
    @Synchronized fun startLogin(c:Context):String {
        val saved=try{read(c)?.let{(a,t)->t.fill(0);a}.orEmpty()}catch(_:Exception){""}
        val pending=c.prefs.getString(PENDING,null).orEmpty()
        // Reuse the issued registration instead of registering Sona again on every retry.
        val previous=saved.ifEmpty{
            if(pending.isEmpty()) "" else org.json.JSONObject().put("client_id",pending).put("subject","").toString()
        }
        epoch++
        configured=false
        return Bridge.openaiLoginStart(hostId(c),previous,Rotation(c.applicationContext,epoch))
    }

    /** True once the sign-in finished. The refresh token was saved during the exchange. */
    @Synchronized fun pollLogin(c:Context):Boolean {
        val account=try{Bridge.openaiLoginPoll()}catch(e:Exception){
            val issued=try{Bridge.openaiLoginClient()}catch(_:Exception){""}
            val signedIn=try{read(c)?.let{(a,t)->t.fill(0);a.isNotEmpty()}==true}catch(_:Exception){false}
            if(issued.isNotEmpty() && !signedIn)c.prefs.edit().putString(PENDING,issued).apply()
            throw e
        }
        if(account.isEmpty())return false
        c.prefs.edit().remove(PENDING).apply()
        val (_,token)=read(c) ?: error("storage")
        try {write(c,account,token)} finally {token.fill(0)}
        configured=true
        return true
    }

    fun cancelLogin(){Bridge.openaiLoginCancel()}

    /** One line per model: slug, tab, display name. */
    fun models(c:Context):List<Pair<String,String>> {
        restore(c)
        return Bridge.openaiModels().lines().filter{it.isNotBlank()}.map{
            val (slug,name)=it.split('\t',limit=2).let{p->p[0] to p.getOrElse(1){p[0]}}
            slug to name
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
                else try{Bridge.openaiRevoke(account,token);true}catch(_:Exception){false}
            } finally {token.fill(0)}
        }
        Bridge.openaiForget()
        val ks=keys()
        if(ks.containsAlias(alias))ks.deleteEntry(alias)
        val f=file(c)
        f.delete()
        check(!ks.containsAlias(alias) && !f.exists()){"storage"}
        c.prefs.edit().remove(MODEL).remove(MODEL_NAME).remove(PENDING).apply()
        return when(revoked){
            true->"Von ChatGPT abgemeldet. Zugang widerrufen und gelöscht."
            false->"Lokal abgemeldet. OpenAI hat den Widerruf nicht bestätigt. Sona lässt sich auch in den ChatGPT-Einstellungen trennen."
            null->"Abgemeldet."
        }
    }
}
