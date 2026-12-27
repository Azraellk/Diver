//! The user's keys, in the system's credential store.

use keyring::Entry;

const NAME: &str = "Diver";
/// What the app was called before. Keys saved then still work.
const EARLIER: &str = "Waveform";

fn entry(key: &str) -> Option<Entry> {
    let service = std::env::var("DIVER_KEY_NAME").unwrap_or_else(|_| NAME.into());
    Entry::new(&service, key).ok()
}

fn earlier(key: &str) -> Option<Entry> {
    // Tests that use a name of their own never see the user's keys.
    let service = match std::env::var("DIVER_EARLIER_KEY_NAME") {
        Ok(name) => name,
        Err(_) if std::env::var_os("DIVER_KEY_NAME").is_some() => return None,
        Err(_) => EARLIER.into(),
    };
    Entry::new(&service, key).ok()
}

pub fn read(key: &str) -> Option<String> {
    let entry = entry(key)?;
    if let Ok(saved) = entry.get_password() {
        return Some(saved);
    }
    let saved = earlier(key)?.get_password().ok()?;
    // If this fails, it is read from the earlier place again next time.
    let _ = entry.set_password(&saved);
    Some(saved)
}

/// Saves a key, or removes it when there is none.
pub fn write(key: &str, value: Option<&str>) -> Option<()> {
    let entry = entry(key)?;
    if let Some(v) = value {
        return entry.set_password(v).ok();
    }
    let _ = entry.delete_credential();
    // Otherwise it would come back from there.
    if let Some(e) = earlier(key) {
        let _ = e.delete_credential();
    }
    Some(())
}
