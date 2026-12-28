//! Whether a version's list of files (`files.txt`) is the one its authors
//! signed (`files.txt.sig`, Ed25519). The list has the archive's size and
//! SHA-256, so the signature covers the archive too: whoever changes the
//! files on the mirror, or on the way from it, cannot sign them.

use ed25519_dalek::{Signature, VerifyingKey};

/// The public keys of Quake Zero's releases: `SIGNING_KEYS` in
/// `code/tools/place_launcher.py` of `foressssst/quakezero`. A release is
/// signed with one of them.
const KEYS: [&str; 2] = [
    "9e9f178955e8b7ca27a0f1de141f9344128212838a58b6dc92d3d479b1d6050a",
    "880b452fa542351a20cec55185ff2533a04cd9d91c36a1f46b8dac793cff7e32",
];

/// Why a signature is not accepted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    /// It is not 128 hexadecimal digits: an error page, a cut file.
    Unreadable,
    /// It is not of this list and this version, or not by these keys.
    Wrong,
}

/// Checks that `signature` (the text of `files.txt.sig`) signs `files` (the
/// bytes of `files.txt`) as those of `version`. The version is part of what
/// is signed: an old release cannot be passed off as a new one.
pub fn check(version: &str, files: &[u8], signature: &[u8]) -> Result<(), Fault> {
    let signature = std::str::from_utf8(signature)
        .ok()
        .and_then(|text| unhex::<64>(text.trim()))
        .ok_or(Fault::Unreadable)?;
    let signature = Signature::from_bytes(&signature);
    let mut message = format!("quakezero files v{version}\n").into_bytes();
    message.extend_from_slice(files);
    let signed = KEYS
        .iter()
        .filter_map(|key| VerifyingKey::from_bytes(&unhex(key)?).ok())
        .any(|key| key.verify_strict(&message, &signature).is_ok());
    if signed { Ok(()) } else { Err(Fault::Wrong) }
}

/// The `N` bytes written as `text`, two hexadecimal digits each.
fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits = text.as_bytes();
    if digits.len() != N * 2 {
        return None;
    }
    let digit = |c: u8| (c as char).to_digit(16);
    let mut bytes = [0; N];
    for (byte, pair) in bytes.iter_mut().zip(digits.as_chunks::<2>().0) {
        *byte = (digit(pair[0])? * 16 + digit(pair[1])?) as u8;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `files.txt` of 4.1.0 and its signature, as they are on the mirror.
    const FILES: &str = "\
ioquakelive-linux-arm64.zip 42550751 7c448731d6fa55a5b15c55c135390447df23e6c828d33983a2f0cd6f3dc8d709
ioquakelive-linux-x86_64.zip 42369751 cb7935845ee05d158ad30b0c32cf7b6d560344bc6ec076e34c002efc18c78e1b
ioquakelive-macos-arm64.zip 36212053 a9dc65b885b2d646a24d8f13e9488349c0710b7926a0cba093ee569c4bbfc11f
ioquakelive-macos-x86_64.zip 37897024 c1128f34e3cd8b629999d850ad7a8d75bc3f54f51c16be6f3b305d1a68b93479
ioquakelive-windows-arm64.zip 40305960 c6018dceddeb8641467484f795a20993e7076b38692db1b7da851f778635734a
ioquakelive-windows-x64.zip 41569740 aecddbc8ce4e3da829f18428ed62fc4d3b65b1467803dfe22d4f83870b20e32a
quakezero-linux-arm64.zip 35945653 e6bf93960280f27c7b6b8f7eb635770c704b6fe62beb6fbe810622dc40004df6
quakezero-linux-x86_64.zip 35864625 f80448a282146cb250cb466a40e2deea899c50c3fd8424ad9c0246b1cf67814a
quakezero-macos-arm64.zip 36211562 a30ad6ee6bb4a5847551b05602ab2120f94038788b300191cf0b5dc16ebc017f
quakezero-macos-x86_64.zip 37896533 e9c92431219c288baa0822acec1b7e0fee72c770d4e7487dea1ca9ee436e61a1
quakezero-windows-arm64.zip 34670732 e22220cf7ba1703c4964af91562997ea2ab84702051d2bdd5da8f3c78124435d
quakezero-windows-x64.zip 35466130 45c8519065c777df3b9897393219312f862dbbad2ef9adda6c489d1cd69b74f2
";
    const SIGNATURE: &str = "4329ea0a997509f1c469b8c18c89d0f5d26dd61d6f4c7685c486ba7f79fec40560b83db1419baad72c32a9e1518cdfbeba2d1ee2f0b16e18f4c7ec40c33aa40e\n";

    #[test]
    fn accepts_a_release_as_published() {
        assert_eq!(
            check("4.1.0", FILES.as_bytes(), SIGNATURE.as_bytes()),
            Ok(())
        );
    }

    #[test]
    fn refuses_what_was_changed() {
        let changed = FILES.replace("45c8519065", "45c8519066");
        assert_ne!(changed, FILES);
        let wrong = Err(Fault::Wrong);
        let signature = SIGNATURE.as_bytes();
        assert_eq!(check("4.1.0", changed.as_bytes(), signature), wrong);
        // Another version's files, and a line added.
        assert_eq!(check("4.1.1", FILES.as_bytes(), signature), wrong);
        let longer = format!("{FILES}x 1 2\n");
        assert_eq!(check("4.1.0", longer.as_bytes(), signature), wrong);
        let other = SIGNATURE.replacen('4', "5", 1);
        assert_eq!(check("4.1.0", FILES.as_bytes(), other.as_bytes()), wrong);
    }

    #[test]
    fn refuses_what_is_no_signature() {
        for text in [
            &b""[..],
            b"<html>404</html>",
            b"\xff\xfe",
            &SIGNATURE.as_bytes()[..127],
            "é".repeat(64).as_bytes(),
        ] {
            assert_eq!(
                check("4.1.0", FILES.as_bytes(), text),
                Err(Fault::Unreadable)
            );
        }
    }

    /// A mistyped key would only show when a release is signed with it.
    #[test]
    fn the_keys_are_keys() {
        for key in KEYS {
            let key = VerifyingKey::from_bytes(&unhex(key).unwrap()).unwrap();
            assert!(!key.is_weak());
        }
    }
}
