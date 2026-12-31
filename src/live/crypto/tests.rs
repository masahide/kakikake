use super::*;
use std::fs;

const VAULT: &str = "0123456789abcdef0123456789abcdef";

#[test]
fn envelopes_bind_field_order_lengths_and_format() {
    use aes_gcm::aead::{Aead, Payload};

    let key = Key::generate().unwrap();
    let other = Key::generate().unwrap();
    let context = ["ab", "c", "文"];
    let cipher = key.seal(&context, b"memo").unwrap();
    assert_eq!(&cipher[..4], b"KKG1");
    assert_eq!(cipher.len(), 4 + 12 + 4 + 16);
    assert_ne!(cipher[4..16], key.seal(&context, b"memo").unwrap()[4..16]);
    let expected_aad = b"KKG1\0\0\0\x03\0\0\0\x02ab\0\0\0\x01c\0\0\0\x03\xe6\x96\x87";
    let message = Payload {
        msg: &cipher[16..],
        aad: expected_aad,
    };
    let direct = key
        .cipher()
        .unwrap()
        .decrypt(Nonce::from_slice(&cipher[4..16]), message)
        .unwrap();
    assert!(direct == b"memo");
    assert!(key.open(&context, &cipher).unwrap() == b"memo");
    assert!(other.open(&context, &cipher).is_err());
    for wrong in [
        &["a", "bc", "文"][..],
        &["c", "ab", "文"],
        &["ab", "c", "文", ""],
    ] {
        assert!(key.open(wrong, &cipher).is_err());
    }
    assert!(key.seal(&[], b"memo").is_err());
    assert!(
        key.open(&context, &key.seal(&context, b"").unwrap())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn rejects_corrupt_truncated_and_extended_envelopes() {
    let key = Key::generate().unwrap();
    let context = [VAULT, "body", "file", "version", "location"];
    let mut cipher = key.seal(&context, b"memo").unwrap();
    for index in 0..cipher.len() {
        assert!(key.open(&context, &cipher[..index]).is_err());
        cipher[index] ^= 1;
        assert!(key.open(&context, &cipher).is_err());
        cipher[index] ^= 1;
    }
    cipher.push(0);
    assert!(key.open(&context, &cipher).is_err());
}

#[test]
fn private_directory_and_key_round_trip() {
    let root = tempfile::tempdir().unwrap();
    let private = root.path().join("managed");
    create_private_dir(&private).unwrap();
    check_private_dir(&private).unwrap();
    assert!(create_private_dir(&private).is_err());
    let path = private.join("vault.key");
    let key = Key::generate().unwrap();
    key.protect(&path, "vault-1").unwrap();
    let loaded = Key::load(&path, "vault-1").unwrap();
    assert!(loaded.0 == key.0);
    assert!(Key::load(&path, "local").is_err());
    assert!(Key::import(&path).is_err());
    assert!(Key::generate().unwrap().protect(&path, "vault-1").is_err());
    assert!(Key::load(&path, "vault-1").unwrap().0 == key.0);
    let mut data = Zeroizing::new(fs::read(&path).unwrap());
    #[cfg(windows)]
    assert!(!data.windows(KEY_LEN).any(|w| w == key.0.as_slice()));
    *data.last_mut().unwrap() ^= 1;
    fs::write(&path, &*data).unwrap();
    assert!(Key::load(&path, "vault-1").is_err());
}

#[test]
fn recovery_round_trip() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("backup.key");
    let key = Key::generate().unwrap();
    key.export(&path, VAULT).unwrap();
    let (id, loaded) = Key::import(&path).unwrap();
    assert_eq!(id, VAULT);
    assert!(loaded.0 == key.0);
    assert!(Key::generate().unwrap().export(&path, VAULT).is_err());
    assert!(Key::import(&path).unwrap().1.0 == key.0);
    let copy_dir = root.path().join("second");
    create_private_dir(&copy_dir).unwrap();
    let copy = copy_dir.join("import.key");
    let data = Zeroizing::new(fs::read(&path).unwrap());
    assert_eq!(data.len(), 100);
    assert!(data[68..] == *Sha256::digest(&data[..68]));
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&copy)
            .unwrap()
            .write_all(&data)
            .unwrap();
    }
    // 転送先でも所有者を本人に限定する。管理者権限の Windows では
    // 通常のファイル作成で所有者が Administrators になる場合がある。
    #[cfg(windows)]
    write_key(&copy, Kind::Recovery, &data).unwrap();
    let (_, transferred) = Key::import(&copy).unwrap();
    assert!(transferred.0 == key.0);
    assert!(Key::load(&copy, "vault-1").is_err());
}

#[test]
fn recovery_rejects_bad_vault_ids_corruption_and_oversized_files() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("backup.key");
    let key = Key::generate().unwrap();
    for invalid in [
        "",
        "0123",
        &VAULT.to_uppercase(),
        &"z".repeat(32),
        &"a".repeat(33),
    ] {
        assert!(key.export(&path, invalid).is_err());
        assert!(!path.exists());
    }
    key.export(&path, VAULT).unwrap();
    let mut data = Zeroizing::new(fs::read(&path).unwrap());
    for index in [0, 4, 36, 99] {
        data[index] ^= 1;
        fs::write(&path, &*data).unwrap();
        assert!(Key::import(&path).is_err());
        data[index] ^= 1;
    }
    fs::write(&path, &data[..99]).unwrap();
    assert!(Key::import(&path).is_err());
    fs::write(&path, vec![0; MAX_KEY_FILE + 1]).unwrap();
    assert!(Key::import(&path).is_err());
}

#[test]
fn rejects_parent_traversal_and_hard_links() {
    let root = tempfile::tempdir().unwrap();
    let key = Key::generate().unwrap();
    let path = root.path().join("backup.key");
    let nested = root.path().join("child");
    fs::create_dir(&nested).unwrap();
    assert!(key.export(&nested.join("../backup.key"), VAULT).is_err());
    assert!(!path.exists());
    key.export(&path, VAULT).unwrap();
    let link = root.path().join("linked.key");
    if let Err(error) = fs::hard_link(&path, &link) {
        // Restricted Windows tokens may forbid even a temporary link.
        if matches!(
            error.kind(),
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::Unsupported
        ) {
            assert!(!link.exists());
            return;
        }
        panic!("hard-link fixture failed: {error}");
    }
    assert!(Key::import(&link).is_err());
    assert!(Key::import(&path).is_err());
}

#[cfg(windows)]
#[test]
fn windows_rejects_streams_devices_and_unprotected_management_directories() {
    let root = tempfile::tempdir().unwrap();
    let key = Key::generate().unwrap();
    for name in [
        "backup.key:stream",
        "NUL.txt",
        "com1",
        "LPT¹.dat",
        "key.",
        "key ",
    ] {
        assert!(matches!(
            key.export(&root.path().join(name), VAULT),
            Err(CryptoError::Invalid)
        ));
    }
    let private = root.path().canonicalize().unwrap().join("保管");
    create_private_dir(&private).unwrap();
    let child = private.join("child");
    fs::create_dir(&child).unwrap();
    assert!(check_private_dir(&child).is_err());
    assert!(key.protect(&child.join("key"), "local").is_err());
    assert!(!child.join("key").exists());
}

#[cfg(unix)]
#[test]
fn unix_rejects_linked_paths_and_loosened_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let root = tempfile::tempdir().unwrap();
    let private = root.path().join("private");
    create_private_dir(&private).unwrap();
    let alias = root.path().join("alias");
    symlink(&private, &alias).unwrap();
    let key = Key::generate().unwrap();
    assert!(key.export(&alias.join("backup.key"), VAULT).is_err());
    let path = private.join("vault.key");
    key.protect(&path, "vault").unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(Key::load(&path, "vault").is_err());
    fs::set_permissions(&private, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(check_private_dir(&private).is_err());
}
