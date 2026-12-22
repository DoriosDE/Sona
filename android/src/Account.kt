package de.sona.ime

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.nio.ByteBuffer
import java.security.KeyStore
import java.util.concurrent.Executors
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

internal enum class Mode(val title: String, val badge: String) {
    VOSK("Vosk","Vosk · offline"), CLOUD("Anthropic","Anthropic · Cloud"),
    OPENAI("OpenAI","OpenAI · Cloud"), MOCK("Mock","Mock · Testmodus")
}
internal val Context.mode: Mode get() {
    val old = if (prefs.getBoolean("mock",false)) Mode.MOCK else Mode.VOSK
    return Mode.entries.firstOrNull { it.name == prefs.getString("provider",old.name) } ?: Mode.VOSK
}
internal fun Context.useMode(mode:Mode)=prefs.edit().putString("provider",mode.name).apply()

/** The mock replaces the provider for tests and gives it back afterwards. */
internal fun Context.useMock(on:Boolean){
    if(on==(mode==Mode.MOCK))return
    if(on)prefs.edit().putString("providerBeforeMock",mode.name).putString("provider",Mode.MOCK.name).apply()
    else useMode(Mode.entries.firstOrNull{it.name==prefs.getString("providerBeforeMock",null) && it!=Mode.MOCK} ?: Mode.VOSK)
}
/** After signing out. Also applies to the provider that waits behind the mock. */
internal fun Context.leaveMode(gone:Mode){
    if(mode==gone)useMode(Mode.VOSK)
    if(prefs.getString("providerBeforeMock",null)==gone.name)prefs.edit().remove("providerBeforeMock").apply()
}

/** The same thread owns the Rust engine for the setup screen and keyboard. */
internal object Account {
    @Volatile var lastReport=""
    /** Times of the last inserted dictation, without any text. */
    @Volatile var lastTimes=""
    val worker = Executors.newSingleThreadExecutor()
    private const val alias=Envelope.alias
    private const val provider="AndroidKeyStore"
    private var epoch=0L
    private var configured=false
    @Volatile var temporary=false
        private set
    private fun file(c:Context)=AtomicFile(File(c.noBackupFilesDir,"voice.v1"))
    private fun keys()=KeyStore.getInstance(provider).apply { load(null) }

    private fun key(create:Boolean):SecretKey {
        val ks=keys()
        (ks.getKey(alias,null) as? SecretKey)?.let{return it}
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

    private fun AtomicFile.exists()=baseFile.exists() || File(baseFile.path+".bak").exists()
    private fun decode(c:Context)=Envelope.open(file(c).readFully(),key(false))

    private fun write(c:Context,id:String,token:ByteArray,expiry:Long){
        val plain=Envelope.record(id,token,expiry)
        try {
            val blob=Envelope.seal(plain,key(true))
            val target=file(c)
            val output=target.startWrite()
            try {output.write(blob);target.finishWrite(output)}
            catch(e:Exception){target.failWrite(output);throw e}
            val copy=decode(c)
            try {check(plain.contentEquals(copy)){"storage"}} finally {copy.fill(0)}
        } finally {plain.fill(0)}
    }

    /** Called from Rust on a Tokio worker. Never let an old request undo logout. */
    class Rotation(private val context:Context,private val id:String,private val generation:Long,private var initial:Boolean=false){
        fun save(token:ByteArray,expiry:Long):Boolean = synchronized(Account){
            try {
                if(generation != (if(initial) epoch+1 else epoch)) false
                else {
                    write(context,id,token,expiry)
                    if(initial){epoch=generation;initial=false}
                    true
                }
            } catch(_:Exception){false} finally {token.fill(0)}
        }
    }

    // Called only on worker. No Account monitor held across the network call.
    fun complete(c:Context,code:ByteArray){
        val id=Bridge.loginClient()
        check(id.isNotEmpty()){"expired"}
        val target=synchronized(this){Rotation(c.applicationContext,id,epoch+1,true)}
        Bridge.loginFinish(code,target)
        synchronized(this){configured=true;temporary=false}
    }

    @Synchronized fun signedIn(c:Context)=temporary ||
        (file(c).exists() && try{decode(c).fill(0);true}catch(_:Exception){false})

    @Synchronized fun status(c:Context):String {
        if(temporary)return "Zugang nur für diese App-Sitzung"
        if(!file(c).exists())return "Kein Zugang gespeichert"
        val data=decode(c)
        try {
            val expiry=ByteBuffer.wrap(data).long
            return if(expiry>0) "OAuth gespeichert · Letzter Access-Token bis "+java.text.DateFormat.getDateTimeInstance().format(java.util.Date(expiry))
                else "OAuth gespeichert · Noch nicht geprüft"
        } finally {data.fill(0)}
    }

    @Synchronized fun install(c:Context,id:String,token:ByteArray) {
        require(id.length<=1024 && id.all{it.code in 33..126})
        require(token.size in 1..16384 && token.all{it.toInt() in 33..126})
        if(id.isEmpty())check(!file(c).exists()){"logout"}
        val next=epoch+1
        if(id.isNotEmpty())write(c,id,token,0)
        epoch=next
        configured=false
        Bridge.forget()
        Bridge.configure(id,token,if(id.isEmpty())null else Rotation(c.applicationContext,id,next))
        configured=true
        temporary=id.isEmpty()
    }

    @Synchronized fun restore(c:Context){
        if(configured)return
        check(file(c).exists()){"login"}
        try {
            val data=decode(c)
            try {
                val buf=ByteBuffer.wrap(data)
                buf.long
                val size=buf.int
                check(size in 1..1024 && size<buf.remaining())
                val id=String(data,12,size,Charsets.US_ASCII)
                val token=data.copyOfRange(12+size,data.size)
                try {Bridge.configure(id,token,Rotation(c.applicationContext,id,epoch))}
                finally {token.fill(0)}
                configured=true
            } finally {data.fill(0)}
        } catch(_:Exception){error("storage")}
    }

    @Synchronized fun logout(c:Context){
        lastReport=""
        epoch++
        configured=false
        temporary=false
        Bridge.forget()
        val ks=keys()
        if(ks.containsAlias(alias))ks.deleteEntry(alias)
        val f=file(c)
        f.delete()
        check(!ks.containsAlias(alias) && !f.exists()){"storage"}
    }
}
