//! Secrets in the Windows Credential Manager, where only this user can read them.

use super::wide;
use joki_core::tr;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_MAX_CREDENTIAL_BLOB_SIZE,
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
};

/// An updated app is the same app here, so it can read its own secrets.
pub const HAND_OVER: bool = false;

/// Where the user finds it.
pub fn place() -> &'static str {
    "Windows Credential Manager"
}

/// One credential holds only 2560 bytes, so a longer secret is cut into numbered pieces.
fn target(name: &str, piece: usize) -> Vec<u16> {
    match piece {
        0 => wide(&format!("id.zeative.joki/{name}")),
        n => wide(&format!("id.zeative.joki/{name}/{n}")),
    }
}

fn piece(name: &str, n: usize) -> Option<Vec<u8>> {
    let target = target(name, n);
    let mut found: *mut CREDENTIALW = std::ptr::null_mut();
    unsafe {
        CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut found).ok()?;
        let c = &*found;
        let bytes = match c.CredentialBlobSize {
            0 => vec![],
            long => std::slice::from_raw_parts(c.CredentialBlob, long as usize).to_vec(),
        };
        CredFree(found.cast());
        Some(bytes)
    }
}

pub fn read(name: &str) -> Option<Vec<u8>> {
    let mut all = piece(name, 0)?;
    for n in 1.. {
        // A piece that is not full is the last one.
        if all.len() != n * CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            break;
        }
        match piece(name, n) {
            Some(more) => all.extend(more),
            None => break,
        }
    }
    Some(all)
}

pub fn write(name: &str, secret: &[u8]) -> Result<(), String> {
    let most = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;
    let mut pieces: Vec<Vec<u8>> = secret.chunks(most).map(<[u8]>::to_vec).collect();
    // Without this, a full last piece could be followed by an old one.
    if secret.len().is_multiple_of(most) {
        pieces.push(vec![]);
    }
    for (n, piece) in pieces.iter_mut().enumerate() {
        let mut target = target(name, n);
        let mut user = wide("Joki");
        let one = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            UserName: PWSTR(user.as_mut_ptr()),
            CredentialBlobSize: piece.len() as u32,
            CredentialBlob: piece.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        unsafe { CredWriteW(&one, 0) }.map_err(|e| {
            let e = e.message();
            tr!(
                "Credential Manager nolak: {e}",
                "Credential Manager refused: {e}"
            )
        })?;
    }
    Ok(())
}

pub fn delete(name: &str) {
    for n in 0.. {
        let target = target(name, n);
        if unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) }.is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_secret_survives() {
        for long in [0, 10, 2560, 2561, 6000] {
            let secret: Vec<u8> = (0..long).map(|i| (i % 251) as u8).collect();
            write("test", &secret).unwrap();
            assert_eq!(read("test"), Some(secret), "{long} bytes");
        }
        delete("test");
        assert_eq!(read("test"), None);
    }
}
