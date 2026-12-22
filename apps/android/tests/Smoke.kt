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
    fun save(login:String,bytes:ByteArray):Boolean {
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
    check(SpeechMode.stored("CLOUD")==SpeechMode.ANTHROPIC && SpeechMode.stored("other")==null)
    check(SpeechMode.entries.all{SpeechMode.stored(it.name)==it})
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
    check(runCatching { Bridge.anthropicStart(true,"fr-CA") }.isFailure)
    check(runCatching { Bridge.anthropicConfigure("",byteArrayOf(),null) }.isFailure)
    check(runCatching { Bridge.anthropicConfigure("client","private-placeholder".toByteArray(),null) }.isFailure)
    Bridge.anthropicConfigure("","private-placeholder".toByteArray(),null)
    Bridge.anthropicForget()
    check(runCatching { Bridge.anthropicStart(false,"de-AT") }.isFailure)
    println("JNI missing credentials, invalid storage and logout OK")
    val probe=Probe()
    Bridge.anthropicConfigure("test-client","test-refresh".toByteArray(),probe)
    val url=Bridge.anthropicLoginStart()
    check(url.startsWith("https://claude.ai/oauth/authorize?"))
    check(url.contains("code_challenge_method=S256") && !url.contains("code_verifier"))
    check(Bridge.anthropicLoginClient().isNotEmpty() && url.contains("client_id="+Bridge.anthropicLoginClient()))
    check(Bridge.anthropicLoginStart()!=url)
    val failure=runCatching{Bridge.anthropicLoginFinish("synthetic-code#wrong".toByteArray(),probe)}.exceptionOrNull()
    check(failure!=null && !failure.message.orEmpty().contains("synthetic-code"))
    check(Bridge.anthropicLoginClient().isEmpty() && !probe.called)
    Bridge.anthropicLoginStart()
    Bridge.anthropicLoginCancel()
    check(runCatching{Bridge.anthropicLoginFinish("synthetic-code".toByteArray(),probe)}.isFailure)
    check(!probe.called)
    println("JNI PKCE, wrong state, single use and cancel OK")
    Bridge.anthropicLoginStart()
    probe.rotate()
    check(probe.called)
    probe.accept=false
    check(runCatching{probe.rotate()}.isFailure)
    Bridge.anthropicForget()
    check(Bridge.anthropicLoginClient().isEmpty())
    println("JNI rotation and write failure OK")
    Bridge.start("")
    Bridge.push(frame,320)
    check(Bridge.end(false).isEmpty())
    Bridge.start("")
    Bridge.push(frame,320)
    check(Bridge.end(true) == "Hallo von Sona.")
    check(runCatching { Bridge.end(true) }.isFailure)
    println("JNI mock, cancel, restart, single commit OK")
    check(Bridge.anthropicReport().isEmpty())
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
    check(Bridge.defaultPrompt().startsWith("Bereinige den diktierten Text"))
    check(Bridge.cavemanPrompt().startsWith("Überarbeite den diktierten Text im Caveman-Stil."))
    check(runCatching{Bridge.correctStart("anthropic","","","",raw,"de")}.isFailure)
    check(runCatching{Bridge.correctStart("openai","gpt-test","","",raw,"de")}.isFailure)
    check(runCatching{Bridge.correctStart("other","","","",raw,"de")}.isFailure)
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
    val account="{\"type\":\"chatgpt\",\"account_id\":\"acc-1\"}"
    val pair=Envelope.pair(account,"rt-1".toByteArray())
    val (saved,refresh)=Envelope.unpair(Envelope.open(Envelope.seal(pair,key,"de.sona.ime.openai.v1"),key,"de.sona.ime.openai.v1"))
    check(saved==account && refresh.contentEquals("rt-1".toByteArray()))
    check(Envelope.unpair(Envelope.pair("","rt-0".toByteArray())).first.isEmpty())
    check(runCatching{Envelope.open(Envelope.seal(pair,key,"de.sona.ime.openai.v1"),key)}.isFailure)
    println("OpenAI envelope pair, label binding OK")
    val signIn=Bridge.openaiLoginStart(probe)
    check(signIn.startsWith("https://auth.openai.com/oauth/authorize?response_type=code&client_id=app_EMoamEEZ73f0CkXaXp7hrann&"))
    check(signIn.contains("redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback") || signIn.contains("redirect_uri=http%3A%2F%2Flocalhost%3A1457%2Fauth%2Fcallback"))
    check(signIn.endsWith("&originator=sona") && !signIn.contains("code_verifier") && !signIn.contains("nonce"))
    check(Bridge.openaiLoginPoll().isEmpty())
    Bridge.openaiLoginCancel()
    check(runCatching{Bridge.openaiLoginPoll()}.isFailure)
    check(Bridge.openaiReport().isEmpty())
    check(runCatching{Bridge.openaiConfigure("{}","rt".toByteArray(),probe)}.isFailure)
    check(runCatching{Bridge.openaiConfigure("{\"client_id\":\"oaiapp_1\",\"subject\":\"u\"}","rt-1".toByteArray(),probe)}.isFailure)
    check(runCatching{Bridge.openaiModels()}.isFailure)
    Bridge.openaiConfigure(account,"rt-1".toByteArray(),probe)
    check(runCatching{Bridge.correctStart("openai","bad slug","","",raw,"de")}.isFailure)
    Bridge.openaiForget()
    check(Bridge.openaiWarmUp().isEmpty())
    check(runCatching{Bridge.openaiStart("de-DE")}.isFailure)
    check(Bridge.openaiVoiceFailure().isEmpty())
    check(runCatching{Bridge.openaiModels()}.isFailure)
    check(!probe.openaiSaved)
    println("JNI OpenAI sign-in URL, cancel, legacy account, configure and forget OK")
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
