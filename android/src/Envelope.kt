package de.sona.ime

import java.nio.ByteBuffer
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Format v1: provider-generated 96-bit IV, AES-GCM ciphertext and 128-bit tag.
 *  The label binds a blob to its purpose, so one provider's file never opens as another's. */
internal object Envelope {
    const val alias="de.sona.ime.voice.v1"
    fun open(blob:ByteArray,key:SecretKey,label:String=alias):ByteArray {
        check(blob.size in 42..17500){"storage"}
        val dec=Cipher.getInstance("AES/GCM/NoPadding")
        dec.init(Cipher.DECRYPT_MODE,key,GCMParameterSpec(128,blob,0,12))
        dec.updateAAD(label.toByteArray())
        return dec.doFinal(blob,12,blob.size-12)
    }
    fun seal(plain:ByteArray,key:SecretKey,label:String=alias):ByteArray {
        val enc=Cipher.getInstance("AES/GCM/NoPadding")
        enc.init(Cipher.ENCRYPT_MODE,key)
        enc.updateAAD(label.toByteArray())
        check(enc.iv.size==12)
        return enc.iv+enc.doFinal(plain)
    }
    fun record(id:String,token:ByteArray,expiry:Long):ByteArray {
        val client=id.toByteArray()
        require(client.size in 1..1024 && token.size in 1..16384)
        return ByteBuffer.allocate(12+client.size+token.size)
            .putLong(expiry).putInt(client.size).put(client).put(token).array()
    }
    /** OpenAI: account JSON (empty until sign-in completes) and refresh token. */
    fun pair(account:String,token:ByteArray):ByteArray {
        val id=account.toByteArray()
        require(id.size in 0..4096 && token.size in 1..16384)
        return ByteBuffer.allocate(4+id.size+token.size).putInt(id.size).put(id).put(token).array()
    }
    fun unpair(data:ByteArray):Pair<String,ByteArray> {
        val size=ByteBuffer.wrap(data).int
        check(size in 0..4096 && 4+size<data.size){"storage"}
        return String(data,4,size,Charsets.UTF_8) to data.copyOfRange(4+size,data.size)
    }
}
