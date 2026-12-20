package de.sona.ime

import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder

class Probe {
    var accept=true
    var called=false
    external fun remote(draft:Boolean): String
    external fun rotate(): String
    external fun correct(text:String,delayMs:Int,fail:Boolean): String
    var openaiSaved=false
    fun save(bytes:ByteArray):Boolean {
        bytes.fill(0)
        openaiSaved=true
        return accept
    }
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
    val raw="wir treffen uns äh am dienstag nein am mittwoch um 14 uhr"
    fun poll():String {
        repeat(400){
            val r=Bridge.correctPoll()
            if(r.isNotEmpty())return r
            Thread.sleep(5)
        }
        error("correction did not finish")
    }
    check(Bridge.defaultPrompt().startsWith("Überarbeite den diktierten Text im Caveman-Stil."))
    check(runCatching{Bridge.correctStart("anthropic","","",raw,"de")}.isFailure)
    check(runCatching{Bridge.correctStart("openai","gpt-test","",raw,"de")}.isFailure)
    check(runCatching{Bridge.correctStart("other","","",raw,"de")}.isFailure)
    check(runCatching{Bridge.correctPoll()}.isFailure)
    probe.correct(raw,0,false)
    check(poll()=="Wir treffen uns am Mittwoch um 14 Uhr.")
    check(runCatching{Bridge.correctPoll()}.isFailure)
    probe.correct(raw,0,true)
    val gone=runCatching{poll()}.exceptionOrNull()
    check(gone?.message=="selected model is no longer available")
    probe.correct(raw,5000,false)
    check(Bridge.correctPoll().isEmpty())
    check(runCatching{probe.correct(raw,0,false)}.isFailure)
    Bridge.correctCancel()
    check(runCatching{Bridge.correctPoll()}.isFailure)
    Bridge.start("")
    Bridge.push(frame,320)
    check(Bridge.end(true)=="Hallo von Sona.")
    check(Bridge.correctParameters().isEmpty())
    check(Bridge.correctReport().isEmpty())
    println("JNI correction poll, model loss, busy, take original and no login, empty report OK")
    val pair=Envelope.pair("{\"client_id\":\"oaiapp_1\",\"subject\":\"u\"}","rt-1".toByteArray())
    val (account,refresh)=Envelope.unpair(Envelope.open(Envelope.seal(pair,key,"de.sona.ime.openai.v1"),key,"de.sona.ime.openai.v1"))
    check(account.contains("oaiapp_1") && refresh.contentEquals("rt-1".toByteArray()))
    check(Envelope.unpair(Envelope.pair("","rt-0".toByteArray())).first.isEmpty())
    check(runCatching{Envelope.open(Envelope.seal(pair,key,"de.sona.ime.openai.v1"),key)}.isFailure)
    println("OpenAI envelope pair, label binding OK")
    val host=Bridge.openaiHostId()
    check(Regex("urn:uuid:[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}").matches(host))
    check(runCatching{Bridge.openaiLoginStart("not-a-host","",probe)}.isFailure)
    val signIn=Bridge.openaiLoginStart(host,"",probe)
    check(signIn.startsWith("https://auth.openai.com/api/accounts/authorize?"))
    check(signIn.contains("client_id=dynamic_agent_client") && signIn.contains("agent_name_hint=Sona"))
    check(signIn.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A") && signIn.contains("chatgpt.tokens.use.direct"))
    check(!signIn.contains("code_verifier"))
    check(Bridge.openaiLoginPoll().isEmpty())
    val returning=Bridge.openaiLoginStart(host,"{\"client_id\":\"oaiapp_1\",\"subject\":\"u\"}",probe)
    check(returning.contains("client_id=oaiapp_1") && !returning.contains("agent_name_hint"))
    Bridge.openaiLoginCancel()
    check(runCatching{Bridge.openaiLoginPoll()}.isFailure)
    check(Bridge.openaiReport().isEmpty() && Bridge.openaiLoginClient().isEmpty())
    val pending=Bridge.openaiLoginStart(host,"{\"client_id\":\"oaiapp_pending\",\"subject\":\"\"}",probe)
    check(pending.contains("client_id=oaiapp_pending") && !pending.contains("agent_name_hint"))
    Bridge.openaiLoginCancel()
    check(runCatching{Bridge.openaiConfigure("{}","rt".toByteArray(),probe)}.isFailure)
    check(runCatching{Bridge.openaiModels()}.isFailure)
    Bridge.openaiConfigure("{\"client_id\":\"oaiapp_1\",\"subject\":\"u\"}","rt-1".toByteArray(),probe)
    check(runCatching{Bridge.correctStart("openai","bad slug","",raw,"de")}.isFailure)
    Bridge.openaiForget()
    check(runCatching{Bridge.openaiModels()}.isFailure)
    check(!probe.openaiSaved)
    println("JNI OpenAI sign-in URL, returning account, cancel, configure and forget OK")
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
