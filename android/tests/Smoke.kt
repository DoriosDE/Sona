package de.sona.ime

import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder

class Probe {
    var accept=true
    var called=false
    external fun remote(draft:Boolean): String
    external fun rotate(): String
    fun save(bytes:ByteArray,expiry:Long):Boolean {
        check(expiry==123000L && bytes.contentEquals("synthetic-rotation".toByteArray()))
        bytes.fill(0)
        called=true
        return accept
    }
}
fun main(args: Array<String>) {
    val generator=javax.crypto.KeyGenerator.getInstance("AES").apply {init(256)}
    val key=generator.generateKey()
    val record=Envelope.record("client","test-refresh".toByteArray(),12345)
    val sealed=Envelope.seal(record,key)
    check(!sealed.contentEquals(Envelope.seal(record,key)))
    check(record.contentEquals(Envelope.open(sealed,key)))
    check(runCatching{Envelope.open(sealed,generator.generateKey())}.isFailure)
    sealed[15]=(sealed[15].toInt() xor 1).toByte()
    check(runCatching{Envelope.open(sealed,key)}.isFailure)
    println("Credential envelope round trip, fresh IV, wrong key and tamper rejection OK")
    val frame = ShortArray(320)
    check(runCatching { Bridge.cloudStart(true,"fr-CA") }.isFailure)
    check(runCatching { Bridge.configure("",byteArrayOf(),null) }.isFailure)
    check(runCatching { Bridge.configure("client","private-placeholder".toByteArray(),null) }.isFailure)
    Bridge.configure("","private-placeholder".toByteArray(),null)
    Bridge.forget()
    check(runCatching { Bridge.cloudStart(false,"de-AT") }.isFailure)
    println("JNI missing credentials, invalid storage and logout OK")
    val probe=Probe()
    Bridge.configure("test-client","test-refresh".toByteArray(),probe)
    val url=Bridge.loginStart()
    check(url.startsWith("https://claude.ai/oauth/authorize?"))
    check(url.contains("code_challenge_method=S256") && !url.contains("code_verifier"))
    check(Bridge.loginClient().isNotEmpty() && url.contains("client_id="+Bridge.loginClient()))
    check(Bridge.loginStart()!=url)
    val failure=runCatching{Bridge.loginFinish("synthetic-code#wrong".toByteArray(),probe)}.exceptionOrNull()
    check(failure!=null && !failure.message.orEmpty().contains("synthetic-code"))
    check(Bridge.loginClient().isEmpty() && !probe.called)
    Bridge.loginStart()
    Bridge.loginCancel()
    check(runCatching{Bridge.loginFinish("synthetic-code".toByteArray(),probe)}.isFailure)
    check(!probe.called)
    println("JNI PKCE, wrong state, single use and cancel OK")
    Bridge.loginStart()
    probe.rotate()
    check(probe.called)
    probe.accept=false
    check(runCatching{probe.rotate()}.isFailure)
    Bridge.forget()
    check(Bridge.loginClient().isEmpty())
    println("JNI rotation and write failure OK")
    Bridge.start("")
    Bridge.push(frame,320)
    check(Bridge.end(false).isEmpty())
    Bridge.start("")
    Bridge.push(frame,320)
    check(Bridge.end(true) == "Hallo von Sona.")
    check(runCatching { Bridge.end(true) }.isFailure)
    println("JNI mock, cancel, restart, single commit OK")
    val review=Output("Original","Korrektur")
    check(review.take(false)=="Original" && review.take(true)==null)
    val failed=Output("Original",null)
    check(failed.take(true)==null && failed.take(false)=="Original")
    val cancelled=Output("Original","Korrektur")
    cancelled.discard()
    check(cancelled.take(true)==null && cancelled.take(false)==null)
    val stopped=java.util.concurrent.atomic.AtomicBoolean(false)
    fun correct(mode:String)=Bridge.correct("äh hallo sona", "Sona", mode, "", stopped)
    check(correct("OFF")=="äh hallo sona")
    check(correct("LOCAL")=="Hallo Sona.")
    for(mode in listOf("CLAUDE","unknown"))check(runCatching{correct(mode)}.isFailure)
    stopped.set(true)
    check(runCatching{correct("LOCAL")}.isFailure)
    println("Correction bypass, dictionary, cancellation and credential isolation OK")
    check(Bridge.takeReport().isEmpty())
    probe.remote(true)
    var draft=""
    repeat(100){
        if(draft.isEmpty()){draft=Bridge.push(frame,320);Thread.sleep(5)}
    }
    check(draft=="Server-Entwurf")
    check(Bridge.end(true)=="Server-Endtext")
    probe.remote(false)
    repeat(10){check(Bridge.push(frame,320).isEmpty());Thread.sleep(5)}
    check(Bridge.end(true)=="Server-Endtext")
    println("Native preview, corrected final and final-only session without Vosk OK")
    if (args.size == 2) {
        Bridge.start(args[0])
        val audio = ByteBuffer.wrap(File(args[1]).readBytes()).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
        var preview = false
        while (audio.hasRemaining()) {
            val n = minOf(frame.size,audio.remaining())
            audio.get(frame,0,n)
            if (Bridge.push(frame,n).isNotBlank()) preview = true
            Thread.sleep(20)
        }
        val text = Bridge.end(true)
        check(text.isNotBlank())
        println("Offline preview=$preview, text=$text")
    }
}
