package de.sona.ime

import java.nio.ByteBuffer
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Format v1: provider-generated 96-bit IV, AES-GCM ciphertext and 128-bit tag. */
internal object Envelope {
    const val alias="de.sona.ime.voice.v1"
    fun open(blob:ByteArray,key:SecretKey):ByteArray {
        check(blob.size in 42..17500){"storage"}
        val dec=Cipher.getInstance("AES/GCM/NoPadding")
        dec.init(Cipher.DECRYPT_MODE,key,GCMParameterSpec(128,blob,0,12))
        dec.updateAAD(alias.toByteArray())
        return dec.doFinal(blob,12,blob.size-12)
    }
    fun seal(plain:ByteArray,key:SecretKey):ByteArray {
        val enc=Cipher.getInstance("AES/GCM/NoPadding")
        enc.init(Cipher.ENCRYPT_MODE,key)
        enc.updateAAD(alias.toByteArray())
        check(enc.iv.size==12)
        return enc.iv+enc.doFinal(plain)
    }
    fun record(id:String,token:ByteArray,expiry:Long):ByteArray {
        val client=id.toByteArray()
        require(client.size in 1..1024 && token.size in 1..16384)
        return ByteBuffer.allocate(12+client.size+token.size)
            .putLong(expiry).putInt(client.size).put(client).put(token).array()
    }
}
