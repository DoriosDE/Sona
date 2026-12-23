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
    /** The store that Rust calls. */
    var data:ByteArray?=null
    fun read()=data?.copyOf()
    fun write(bytes:ByteArray):Boolean {
        called=true
        if(accept)data=bytes.copyOf()
        return accept
    }
    fun delete():Boolean {
        data=null
        return true
    }
}
private class Entry:CredentialEntry {
    var data:ByteArray?=null
    var fail=false
    override fun read()=data?.copyOf()
    override fun write(data:ByteArray){check(!fail);this.data=data.copyOf()}
    override fun delete(){data=null}
    fun text()=data?.let{String(it)}
}
fun main(args: Array<String>) {
    check(SpeechMode.stored("other")==null)
    check(SpeechMode.entries.all{SpeechMode.stored(it.name)==it})
    val generator=javax.crypto.KeyGenerator.getInstance("AES").apply {init(256)}
    val key=generator.generateKey()
    val record="test-refresh-token".toByteArray()
    val sealed=Envelope.seal(record,key,"a")
    check(!sealed.contentEquals(Envelope.seal(record,key,"a")))
    check(record.contentEquals(Envelope.open(sealed,key,"a")))
    check(runCatching{Envelope.open(sealed,generator.generateKey(),"a")}.isFailure)
    check(runCatching{Envelope.open(sealed,key,"b")}.isFailure)
    sealed[15]=(sealed[15].toInt() xor 1).toByte()
    check(runCatching{Envelope.open(sealed,key,"a")}.isFailure)
    println("Credential envelope round trip, fresh IV, wrong key, wrong label and tamper rejection OK")
    val entry=Entry()
    val guard=CredentialGuard()
    val old=guard.current(entry)
    check(old.write("r1".toByteArray()) && entry.text()=="r1")
    val signIn=guard.candidate(entry)
    check(old.write("r2".toByteArray()) && entry.text()=="r2")
    entry.fail=true
    check(runCatching{signIn.write("n1".toByteArray())}.isFailure && entry.text()=="r2")
    entry.fail=false
    check(old.write("r3".toByteArray()))
    check(signIn.write("n1".toByteArray()) && signIn.write("n2".toByteArray()))
    check(!old.write("r4".toByteArray()) && !old.delete() && entry.text()=="n2")
    val late=guard.candidate(entry)
    guard.invalidate()
    check(guard.current(entry).delete())
    check(!signIn.write("n3".toByteArray()) && !late.write("n4".toByteArray()) && entry.data==null)
    println("Credential guard: failed sign-in keeps the old one, no write after replacement or sign-out OK")
    val frame = ShortArray(320)
    check(runCatching { Bridge.anthropicStart(true,"fr-CA") }.isFailure)
    val probe=Probe()
    check(Bridge.anthropicStatus(probe).isEmpty())
    check(runCatching { Bridge.anthropicRestore(probe) }.isFailure)
    probe.data="{}".toByteArray()
    check(Bridge.anthropicStatus(probe).isEmpty())
    check(runCatching { Bridge.anthropicRestore(probe) }.isFailure)
    check(runCatching { Bridge.anthropicStatus(Any()) }.isFailure)
    probe.data="{\"refresh_token\":\"test-refresh\",\"access_expires_at\":null}".toByteArray()
    check(Bridge.anthropicStatus(probe)=="0")
    Bridge.anthropicRestore(probe)
    Bridge.anthropicSignOut(probe)
    check(probe.data==null)
    check(runCatching { Bridge.anthropicStart(false,"de-AT") }.isFailure)
    println("JNI missing credentials, invalid storage, status and logout OK")
    val url=Bridge.anthropicLoginStart()
    check(url.startsWith("https://claude.ai/oauth/authorize?"))
    check(url.contains("code_challenge_method=S256") && !url.contains("code_verifier"))
    check(Bridge.anthropicLoginPending().isNotEmpty() && url.contains("client_id="))
    check(Bridge.anthropicLoginStart()!=url)
    val failure=runCatching{Bridge.anthropicLoginFinish("synthetic-code#wrong".toByteArray(),probe)}.exceptionOrNull()
    check(failure!=null && !failure.message.orEmpty().contains("synthetic-code"))
    check(Bridge.anthropicLoginPending().isEmpty() && !probe.called)
    Bridge.anthropicLoginStart()
    Bridge.anthropicLoginCancel()
    check(runCatching{Bridge.anthropicLoginFinish("synthetic-code".toByteArray(),probe)}.isFailure)
    check(!probe.called)
    println("JNI PKCE, wrong state, single use and cancel OK")
    Bridge.anthropicLoginStart()
    probe.rotate()
    check(probe.called && Bridge.anthropicStatus(probe)=="123")
    probe.accept=false
    check(runCatching{probe.rotate()}.isFailure)
    Bridge.anthropicSignOut(probe)
    check(Bridge.anthropicLoginPending().isEmpty())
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
    fun texts(tags:String)=Bridge.texts(tags).substringAfter("\"error.no-speech\": \"").substringBefore('"')
    check(texts("de-AT,en-US")=="Keine Sprache erkannt" && texts("fr-FR,de-DE")=="Keine Sprache erkannt")
    check(texts("fr-FR")=="No speech recognized" && texts("")=="No speech recognized")
    println("Texts in the first known language, else English OK")
    check(Bridge.prompt("").startsWith("Clean up the dictated text") && Bridge.prompt(Bridge.cavemanPrompt()).startsWith("Revise the dictated text"))
    Bridge.texts("de-DE")
    check(Bridge.prompt("").startsWith("Bereinige den diktierten Text") && Bridge.prompt("Eigener Text")=="Eigener Text")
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
    probe.accept=true
    probe.called=false
    val openaiUrl=Bridge.openaiLoginStart(probe)
    check(openaiUrl.startsWith("https://auth.openai.com/oauth/authorize?response_type=code&client_id=app_EMoamEEZ73f0CkXaXp7hrann&"))
    check(openaiUrl.contains("redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback") || openaiUrl.contains("redirect_uri=http%3A%2F%2Flocalhost%3A1457%2Fauth%2Fcallback"))
    check(openaiUrl.endsWith("&originator=sona") && !openaiUrl.contains("code_verifier") && !openaiUrl.contains("nonce"))
    check(Bridge.openaiLoginPoll().isEmpty())
    Bridge.openaiLoginCancel()
    check(runCatching{Bridge.openaiLoginPoll()}.isFailure)
    check(Bridge.openaiReport().isEmpty())
    probe.data="{}".toByteArray()
    check(Bridge.openaiSignedIn(probe).isEmpty())
    check(runCatching{Bridge.openaiRestore(probe)}.isFailure)
    check(runCatching{Bridge.openaiModels()}.isFailure)
    probe.data="{\"account_id\":\"acc-1\",\"refresh_token\":\"rt-1\"}".toByteArray()
    check(Bridge.openaiSignedIn(probe).isNotEmpty())
    Bridge.openaiRestore(probe)
    check(runCatching{Bridge.correctStart("openai","bad slug","","",raw,"de")}.isFailure)
    probe.data="{}".toByteArray()
    check(Bridge.openaiSignOut(probe).isEmpty() && probe.data==null)
    check(Bridge.openaiWarmUp().isEmpty())
    check(runCatching{Bridge.openaiStart("de-DE")}.isFailure)
    check(Bridge.openaiVoiceFailure().isEmpty())
    check(runCatching{Bridge.openaiModels()}.isFailure)
    check(!probe.called)
    println("JNI OpenAI sign-in URL, cancel, unreadable entry, restore and sign-out OK")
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
