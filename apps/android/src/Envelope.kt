package de.sona.ime

import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Format v1: provider-generated 96-bit IV, AES-GCM ciphertext and 128-bit tag.
 *  The label binds a blob to its purpose, so one provider's file never opens as another's. */
internal object Envelope {
    fun open(blob:ByteArray,key:SecretKey,label:String):ByteArray {
        check(blob.size in 42..17500){"storage"}
        val dec=Cipher.getInstance("AES/GCM/NoPadding")
        dec.init(Cipher.DECRYPT_MODE,key,GCMParameterSpec(128,blob,0,12))
        dec.updateAAD(label.toByteArray())
        return dec.doFinal(blob,12,blob.size-12)
    }
    fun seal(plain:ByteArray,key:SecretKey,label:String):ByteArray {
        val enc=Cipher.getInstance("AES/GCM/NoPadding")
        enc.init(Cipher.ENCRYPT_MODE,key)
        enc.updateAAD(label.toByteArray())
        check(enc.iv.size==12)
        return enc.iv+enc.doFinal(plain)
    }
}
