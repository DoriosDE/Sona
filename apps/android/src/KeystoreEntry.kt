package de.sona.ime

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.security.KeyStore
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey

/** An encrypted file outside the backups. Its own key in the Android Keystore is named [alias]. */
internal class KeystoreEntry(c:Context,name:String,private val alias:String):CredentialEntry {
    private val file=AtomicFile(File(c.noBackupFilesDir,name))
    private fun keys()=KeyStore.getInstance(PROVIDER).apply { load(null) }

    private fun key(create:Boolean):SecretKey {
        (keys().getKey(alias,null) as? SecretKey)?.let{return it}
        check(create){"storage"}
        val spec=KeyGenParameterSpec.Builder(alias,KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256).build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,PROVIDER).run {
            init(spec)
            generateKey()
        }
    }

    /** Cheap enough for the main thread. */
    fun exists()=file.baseFile.exists() || File(file.baseFile.path+".bak").exists()

    override fun read()=if(exists())Envelope.open(file.readFully(),key(false),alias) else null

    /** Reads back, so a silently failing store is noticed. */
    override fun write(data:ByteArray){
        val blob=Envelope.seal(data,key(true),alias)
        val output=file.startWrite()
        try {output.write(blob);file.finishWrite(output)}
        catch(e:Exception){file.failWrite(output);throw e}
        val copy=checkNotNull(read()){"storage"}
        try {check(data.contentEquals(copy)){"storage"}} finally {copy.fill(0)}
    }

    override fun delete(){
        val ks=keys()
        if(ks.containsAlias(alias))ks.deleteEntry(alias)
        file.delete()
        check(!ks.containsAlias(alias) && !exists()){"storage"}
    }

    private companion object {const val PROVIDER="AndroidKeyStore"}
}
