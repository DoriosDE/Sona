//! Uses the real credential store of the operating system. CI unlocks one for this test.
use sona_core::SecretStore;
use sona_credentials::Profile;

#[test]
#[ignore = "needs an unlocked credential store"]
fn an_entry_survives_reopening_the_profile() {
    let dir = std::env::temp_dir().join(format!("sona-keychain-{}", std::process::id()));
    let open = || Profile::open(&dir, "sona.test.v1", true).unwrap();
    open().write(b"placeholder").unwrap();
    assert_eq!(open().read(), Ok(Some(b"placeholder".to_vec())));
    open().delete().unwrap();
    assert_eq!(open().read(), Ok(None));
    std::fs::remove_dir_all(dir).unwrap();
}
