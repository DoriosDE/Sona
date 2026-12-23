package de.sona.ime

/** Where one credential lives. The content is opaque, its format belongs to the provider crate in Rust. */
internal interface CredentialEntry {
    /** Null only without an entry. Throws if it cannot be read. */
    fun read():ByteArray?
    fun write(data:ByteArray)
    fun delete()
}

/**
 * Decides which requests may still change an entry. A request that started before a sign-out or before a
 * newer sign-in must not bring its credential back. Never held across a network call.
 */
internal class CredentialGuard {
    private var generation=0L

    /** For the saved sign-in. */
    @Synchronized fun current(entry:CredentialEntry)=Handle(entry,generation,false)
    /** For a new sign-in. The saved one stays valid until the first successful write. */
    @Synchronized fun candidate(entry:CredentialEntry)=Handle(entry,generation,true)
    /** Every handle given out so far can no longer write or delete. */
    @Synchronized fun invalidate(){generation++}

    /** Called from Rust by these names and signatures, also on a Tokio worker. */
    inner class Handle(private val entry:CredentialEntry,private var issued:Long,private var candidate:Boolean){
        fun read():ByteArray?=synchronized(this@CredentialGuard){entry.read()}
        fun write(data:ByteArray):Boolean=synchronized(this@CredentialGuard){
            try {
                if(issued!=generation)return false
                entry.write(data)
                if(candidate){issued=++generation;candidate=false}
                true
            } finally {data.fill(0)}
        }
        fun delete():Boolean=synchronized(this@CredentialGuard){
            if(issued!=generation)return false
            entry.delete()
            true
        }
    }
}
