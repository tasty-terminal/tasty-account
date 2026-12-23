//! Makes the vector files. The bytes are put together here from the specification and the cipher
//! crates, not with the functions of this crate, so that a mistake in the crate does not end up in
//! the vectors. Every nonce, salt and key is fixed.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use serde_json::{Value, json};
use sha2::Sha256;

const ACCOUNT: &str = "00112233-4455-6677-8899-aabbccddeeff";
const OTHER_ACCOUNT: &str = "00112233-4455-6677-8899-aabbccddeefe";
const MAX_COUNTER: u64 = 9_007_199_254_740_991;

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `N` bytes counting up from `start`.
fn counting<const N: usize>(start: u8) -> [u8; N] {
    std::array::from_fn(|i| start.wrapping_add(i as u8))
}

fn account_bytes(account: &str) -> Vec<u8> {
    let digits = account.replace('-', "");
    (0..16)
        .map(|i| u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn seal(key: &[u8; 32], nonce: &[u8; 24], aad: &[u8], msg: &[u8]) -> Vec<u8> {
    XChaCha20Poly1305::new(<&Key>::from(key))
        .encrypt(<&XNonce>::from(nonce), Payload { msg, aad })
        .unwrap()
}

/// The vector files: name and contents.
pub fn all() -> [(&'static str, Value); 4] {
    [
        ("slot.json", slot()),
        ("password.json", password()),
        ("recovery.json", recovery()),
        ("key_state.json", key_state()),
    ]
}

#[derive(Clone)]
struct Slot {
    account: &'static str,
    slot: u8,
    epoch: u64,
    generation: u64,
}

impl Slot {
    fn aad(&self) -> Vec<u8> {
        [
            b"tasty-account/slot/v1\0".as_slice(),
            &account_bytes(self.account),
            &[self.slot],
            &self.epoch.to_be_bytes(),
            &self.generation.to_be_bytes(),
        ]
        .concat()
    }

    fn json(&self, name: &str, mode: &str, bytes: &[u8]) -> Value {
        json!({
            "name": name,
            "mode": mode,
            "account_id": self.account,
            "slot": self.slot,
            "key_epoch": self.epoch,
            "generation": self.generation,
            "data_key": (mode == "encrypted").then(|| hex(&counting::<32>(0x40))),
            "bytes": hex(bytes),
        })
    }
}

fn with(mut base: Value, extra: Value) -> Value {
    let (Value::Object(map), Value::Object(extra)) = (&mut base, extra) else {
        panic!("not objects")
    };
    map.extend(extra);
    base
}

fn slot() -> Value {
    let key = counting::<32>(0x40);
    let nonce = counting::<24>(0x80);
    let document = b"[tasty_export]\nversion = 1\n".as_slice();
    let base = Slot {
        account: ACCOUNT,
        slot: 1,
        epoch: 3,
        generation: 6,
    };
    let encrypt = |context: &Slot, document: &[u8]| {
        let ct = seal(&key, &nonce, &context.aad(), document);
        [b"TSE1\x01".as_slice(), &nonce, &ct].concat()
    };
    let sealed = encrypt(&base, document);
    let plain = [b"TSP1\x01".as_slice(), document].concat();

    let encrypted = |name: &str, context: &Slot, document: &[u8]| {
        with(
            context.json(name, "encrypted", &encrypt(context, document)),
            json!({
                "nonce": hex(&nonce),
                "aad": hex(&context.aad()),
                "document": hex(document),
            }),
        )
    };
    let largest = Slot {
        slot: 3,
        epoch: MAX_COUNTER,
        generation: MAX_COUNTER,
        ..base.clone()
    };
    let valid = vec![
        encrypted("encrypted", &base, document),
        encrypted("encrypted, empty document", &base, b""),
        encrypted(
            "encrypted, slot 3 and the largest counters",
            &largest,
            document,
        ),
        with(
            base.json("plain", "plain", &plain),
            json!({ "document": hex(document) }),
        ),
        with(
            base.json("plain, empty document", "plain", b"TSP1\x01"),
            json!({ "document": "" }),
        ),
    ];

    let mut invalid = Vec::new();
    let mut reject = |name: &str, context: &Slot, mode: &str, bytes: &[u8], error: &str| {
        invalid.push(with(
            context.json(name, mode, bytes),
            json!({ "error": error }),
        ));
    };
    let auth = "authentication_failed";
    for (name, context) in [
        (
            "other account",
            Slot {
                account: OTHER_ACCOUNT,
                ..base.clone()
            },
        ),
        (
            "other slot",
            Slot {
                slot: 2,
                ..base.clone()
            },
        ),
        (
            "other key epoch",
            Slot {
                epoch: 4,
                ..base.clone()
            },
        ),
        (
            "older generation",
            Slot {
                generation: 5,
                ..base.clone()
            },
        ),
        (
            "newer generation",
            Slot {
                generation: 7,
                ..base.clone()
            },
        ),
    ] {
        reject(name, &context, "encrypted", &sealed, auth);
    }
    let flipped = |at: usize| {
        let mut bytes = sealed.clone();
        bytes[at] ^= 1;
        bytes
    };
    reject("changed nonce", &base, "encrypted", &flipped(5), auth);
    reject("changed ciphertext", &base, "encrypted", &flipped(29), auth);
    let last = sealed.len() - 1;
    reject("changed tag", &base, "encrypted", &flipped(last), auth);
    reject(
        "last byte missing",
        &base,
        "encrypted",
        &sealed[..last],
        auth,
    );
    let longer = [sealed.as_slice(), &[0]].concat();
    reject("one byte too many", &base, "encrypted", &longer, auth);
    // The shortest bytes that can be a header, a nonce and a tag.
    reject("45 bytes", &base, "encrypted", &sealed[..45], auth);
    for len in [0, 4, 5, 28, 29, 44] {
        let name = format!("encrypted, cut to {len} bytes");
        reject(&name, &base, "encrypted", &sealed[..len], "truncated");
    }
    for len in [0, 4] {
        let name = format!("plain, cut to {len} bytes");
        reject(&name, &base, "plain", &plain[..len], "truncated");
    }
    let mismatch = "slot_mode_mismatch";
    reject(
        "plain bytes in encrypted mode",
        &base,
        "encrypted",
        &plain,
        mismatch,
    );
    reject(
        "encrypted bytes in plain mode",
        &base,
        "plain",
        &sealed,
        mismatch,
    );
    for (mode, bytes) in [("encrypted", &sealed), ("plain", &plain)] {
        let mut magic = bytes.clone();
        magic[3] = b'2';
        reject(
            &format!("{mode}, unknown magic"),
            &base,
            mode,
            &magic,
            "unknown_magic",
        );
        for version in [0, 2] {
            let mut other = bytes.clone();
            other[4] = version;
            let name = format!("{mode}, envelope version {version}");
            reject(&name, &base, mode, &other, "unsupported_envelope_version");
        }
    }
    json!({ "valid": valid, "invalid": invalid })
}

fn wrap_aad(label: &str, account: &str, epoch: u64) -> Vec<u8> {
    [
        label.as_bytes(),
        &[0],
        &account_bytes(account),
        &epoch.to_be_bytes(),
    ]
    .concat()
}

struct Lock {
    name: &'static str,
    m_kib: u32,
    t: u32,
    p: u32,
    epoch: u64,
}

fn password() -> Value {
    let label = "tasty-account/key/password/v1";
    // "Pässwörd 한글 Å" composed, and the same text decomposed. ANGSTROM SIGN (U+212B) is a third
    // spelling of the last letter.
    let nfc = "P\u{e4}ssw\u{f6}rd \u{d55c}\u{ae00} \u{c5}";
    let nfd = "Pa\u{308}sswo\u{308}rd \u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af} A\u{30a}";
    let sign = "P\u{e4}ssw\u{f6}rd \u{d55c}\u{ae00} \u{212b}";
    let salt = counting::<16>(0x10);
    let nonce = counting::<24>(0xa0);
    let data_key = counting::<32>(0x40);

    let lock = |lock: &Lock| {
        let params = Params::new(lock.m_kib, lock.t, lock.p, Some(32)).unwrap();
        let mut key = [0; 32];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into_with_memory(
                nfc.as_bytes(),
                &salt,
                &mut key,
                vec![argon2::Block::new(); lock.m_kib as usize],
            )
            .unwrap();
        let aad = wrap_aad(label, ACCOUNT, lock.epoch);
        let ct = seal(&key, &nonce, &aad, &data_key);
        json!({
            "name": lock.name,
            "account_id": ACCOUNT,
            "key_epoch": lock.epoch,
            "password": hex(nfc.as_bytes()),
            "m_kib": lock.m_kib,
            "t": lock.t,
            "p": lock.p,
            "salt": hex(&salt),
            "wrapping_key": hex(&key),
            "nonce": hex(&nonce),
            "aad": hex(&aad),
            "ct": hex(&ct),
            "data_key": hex(&data_key),
        })
    };
    let new = lock(&Lock {
        name: "parameters of a new lock",
        m_kib: 65_536,
        t: 3,
        p: 1,
        epoch: 3,
    });
    let min = lock(&Lock {
        name: "smallest accepted parameters",
        m_kib: 19_456,
        t: 2,
        p: 1,
        epoch: 1,
    });
    let max = lock(&Lock {
        name: "largest accepted parameters",
        m_kib: 262_144,
        t: 10,
        p: 4,
        epoch: MAX_COUNTER,
    });

    // The cases below reuse the cheapest lock and change one value of the input.
    let spelled = |name: &str, password: &str| {
        with(
            min.clone(),
            json!({ "name": name, "password": hex(password.as_bytes()) }),
        )
    };
    let valid = vec![
        spelled("decomposed password", nfd),
        spelled("password with a compatibility character", sign),
        new,
        min.clone(),
        max,
    ];
    let reject = |name: &str, change: Value| {
        let mut case = with(min.clone(), change);
        let map = case.as_object_mut().unwrap();
        for derived in ["wrapping_key", "aad", "data_key"] {
            map.remove(derived);
        }
        with(
            case,
            json!({ "name": name, "error": "authentication_failed" }),
        )
    };
    let unhex = |key: &str| -> Vec<u8> {
        let digits = min[key].as_str().unwrap();
        (0..digits.len() / 2)
            .map(|i| u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).unwrap())
            .collect()
    };
    let mut changed_ct = unhex("ct");
    changed_ct[0] ^= 1;
    // The right wrapping key, but the label of the other lock in the AAD.
    let other_label = seal(
        &unhex("wrapping_key").try_into().unwrap(),
        &nonce,
        &wrap_aad("tasty-account/key/recovery/v1", ACCOUNT, 1),
        &data_key,
    );
    let invalid = vec![
        reject(
            "other password",
            json!({ "password": hex(b"another password") }),
        ),
        reject(
            "space at the end",
            json!({ "password": hex(format!("{nfc} ").as_bytes()) }),
        ),
        reject(
            "other letter case",
            json!({ "password": hex(nfc.to_lowercase().as_bytes()) }),
        ),
        reject("other account", json!({ "account_id": OTHER_ACCOUNT })),
        reject("other key epoch", json!({ "key_epoch": 2 })),
        reject("other salt", json!({ "salt": hex(&counting::<16>(0x11)) })),
        reject("other parameters", json!({ "t": 3 })),
        reject(
            "changed nonce",
            json!({ "nonce": hex(&counting::<24>(0xa1)) }),
        ),
        reject(
            "AAD label of the recovery lock",
            json!({ "ct": hex(&other_label) }),
        ),
        reject("changed ciphertext", json!({ "ct": hex(&changed_ct) })),
    ];
    let new_password = |name: &str, text: &str, accepted: bool| json!({ "name": name, "password": hex(text.as_bytes()), "accepted": accepted });
    json!({
        "valid": valid,
        "invalid": invalid,
        "new_password": [
            new_password("10 code points", "0123456789", true),
            new_password("9 code points", "012345678", false),
            new_password("empty", "", false),
            new_password("10 spaces", "          ", true),
            new_password("18 code points that compose to 9", &"e\u{301}".repeat(9), false),
            new_password("20 code points that compose to 10", &"e\u{301}".repeat(10), true),
            new_password("9 code points in 36 bytes", &"\u{1f511}".repeat(9), false),
        ],
    })
}

/// The notation, computed digit by digit from the bytes.
fn notation(key: &[u8; 16]) -> String {
    let symbols = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ*~$=U";
    let mut n = u128::from_be_bytes(*key);
    let mut text = vec![symbols[(n % 37) as usize]];
    for _ in 0..26 {
        text.push(symbols[(n % 32) as usize]);
        n /= 32;
    }
    text.reverse();
    let groups: Vec<_> = text
        .chunks(4)
        .map(|g| String::from_utf8(g.to_vec()).unwrap())
        .collect();
    groups.join("-")
}

fn recovery() -> Value {
    let label = "tasty-account/key/recovery/v1";
    let key = counting::<16>(0);
    let nonce = counting::<24>(0xc0);
    let data_key = counting::<32>(0x40);
    let mut wrapping_key = [0; 32];
    Hkdf::<Sha256>::new(Some(&account_bytes(ACCOUNT)), &key)
        .expand(label.as_bytes(), &mut wrapping_key)
        .unwrap();
    let aad = wrap_aad(label, ACCOUNT, 3);
    let ct = seal(&wrapping_key, &nonce, &aad, &data_key);
    let input = json!({
        "account_id": ACCOUNT,
        "key_epoch": 3,
        "recovery_key": hex(&key),
        "nonce": hex(&nonce),
        "ct": hex(&ct),
    });
    let reject = |name: &str, change: Value| {
        with(
            with(input.clone(), change),
            json!({ "name": name, "error": "authentication_failed" }),
        )
    };
    let mut changed_ct = ct.clone();
    changed_ct[47] ^= 1;
    // Sealed for the password lock with the same key: only the label of the AAD differs.
    let password_aad = wrap_aad("tasty-account/key/password/v1", ACCOUNT, 3);
    let other_label = seal(&wrapping_key, &nonce, &password_aad, &data_key);
    // The right wrapping key, with one item of the AAD changed at a time.
    let other_account = seal(
        &wrapping_key,
        &nonce,
        &wrap_aad(label, OTHER_ACCOUNT, 3),
        &data_key,
    );

    let mut notations: Vec<_> = [key, [0xff; 16], [0; 16]].to_vec();
    // One key for each check character that is not a digit of the notation.
    notations.extend((32..37_u128).map(u128::to_be_bytes));
    let notations: Vec<_> = notations
        .iter()
        .map(|key| json!({ "recovery_key": hex(key), "text": notation(key) }))
        .collect();
    let typed = |name: &str, text: &str, key: [u8; 16]| json!({ "name": name, "text": text, "recovery_key": hex(&key) });
    let refused =
        |name: &str, text: &str, error: &str| json!({ "name": name, "text": text, "error": error });
    let one = 1_u128.to_be_bytes();
    json!({
        "wrap": {
            "valid": [with(
                input.clone(),
                json!({
                    "name": "recovery key",
                    "wrapping_key": hex(&wrapping_key),
                    "aad": hex(&aad),
                    "data_key": hex(&data_key),
                }),
            )],
            "invalid": [
                reject("other recovery key", json!({ "recovery_key": hex(&counting::<16>(1)) })),
                reject("other account", json!({ "account_id": OTHER_ACCOUNT })),
                reject("other account in the AAD only", json!({ "ct": hex(&other_account) })),
                reject("other key epoch", json!({ "key_epoch": 4 })),
                reject("AAD label of the password lock", json!({ "ct": hex(&other_label) })),
                reject("changed nonce", json!({ "nonce": hex(&counting::<24>(0xc1)) })),
                reject("changed tag", json!({ "ct": hex(&changed_ct) })),
            ],
        },
        "notation": notations,
        "typed": [
            typed("lower case", "0004-1061-050r-3gg2-8a1c-60t3-gf6", key),
            typed("no hyphens", "000410610 50R3GG28A1C60T3GF6", key),
            typed("spaces", "  0004 1061 050R 3GG2 8A1C 60T3 GF6 ", key),
            typed("hyphens elsewhere", "-00041-061050R3GG28A1C--60T3GF6-", key),
            typed("O for 0", "OooO-0000-0000-0000-0000-0000-011", one),
            typed("I and L for 1", "0000-0000-0000-0000-0000-0000-0Il", one),
            typed("lower case check character", "0000-0000-0000-0000-0000-0000-14u", 36_u128.to_be_bytes()),
        ],
        "refused": [
            refused("empty", "", "length"),
            refused("26 characters", "0004-1061-050R-3GG2-8A1C-60T3-GF", "length"),
            refused("28 characters", "0004-1061-050R-3GG2-8A1C-60T3-GF60", "length"),
            refused("unused character", "0004-1061-050R-3GG2-8A1C-60T3-!F6", "unknown_character"),
            refused("U before the check character", "U004-1061-050R-3GG2-8A1C-60T3-GF6", "unknown_character"),
            refused("* before the check character", "0004-1061-050R-3GG2-8A1C-60T3-*F6", "unknown_character"),
            refused("unused check character", "0004-1061-050R-3GG2-8A1C-60T3-GF#", "unknown_character"),
            refused("full-width digit", "\u{ff10}004-1061-050R-3GG2-8A1C-60T3-GF6", "unknown_character"),
            // The value modulo 2^128 is 0, so the check character alone would accept it.
            refused("first character 8", "8000-0000-0000-0000-0000-0000-000", "first_character"),
            refused("first character Z", "ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZ*", "first_character"),
            refused("wrong check character", "0004-1061-050R-3GG2-8A1C-60T3-GF7", "checksum"),
            refused("one character wrong", "0004-1061-050R-3GG2-8A1C-60T4-GF6", "checksum"),
            refused("two characters swapped", "0004-0161-050R-3GG2-8A1C-60T3-GF6", "checksum"),
        ],
    })
}

fn key_state() -> Value {
    let base = || {
        json!({
            "v": 1,
            "mode": "encrypted",
            "key_epoch": 3,
            "kdf": {
                "alg": "argon2id",
                "version": 19,
                "m_kib": 65536,
                "t": 3,
                "p": 1,
                "salt": STANDARD.encode(counting::<16>(0x10)),
            },
            "password_wrap": {
                "nonce": STANDARD.encode(counting::<24>(0xa0)),
                "ct": STANDARD.encode(counting::<48>(0x20)),
            },
            "recovery_wrap": {
                "nonce": STANDARD.encode(counting::<24>(0xc0)),
                "ct": STANDARD.encode(counting::<48>(0x50)),
            },
        })
    };
    // The base with the value at a JSON pointer replaced.
    let set = |pointer: &str, value: Value| {
        let mut state = base();
        *state.pointer_mut(pointer).unwrap() = value;
        state
    };
    let without = |pointer: &str, key: &str| {
        let mut state = base();
        let map = state.pointer_mut(pointer).unwrap().as_object_mut().unwrap();
        map.remove(key).unwrap();
        state
    };
    let plain = |epoch: u64| json!({ "v": 1, "mode": "plain", "key_epoch": epoch });

    let mut valid = vec![
        ("encrypted", base()),
        ("plain", plain(4)),
        ("first key epoch", plain(1)),
        ("largest key epoch", plain(MAX_COUNTER)),
        (
            "unknown keys",
            with(plain(4), json!({ "later": { "a": [1] }, "kdf": 5 })),
        ),
    ];
    let mut invalid = Vec::new();
    for (key, low, high) in [("m_kib", 19_456, 262_144), ("t", 2, 10), ("p", 1, 4)] {
        let pointer = format!("/kdf/{key}");
        valid.push((
            "smallest accepted Argon2id value",
            set(&pointer, json!(low)),
        ));
        valid.push((
            "largest accepted Argon2id value",
            set(&pointer, json!(high)),
        ));
        for (name, value) in [
            ("Argon2id value just below the range", json!(low - 1)),
            ("Argon2id value just above the range", json!(high + 1)),
            (
                "Argon2id value that is right modulo 2^32",
                json!((1_u64 << 32) + low),
            ),
        ] {
            invalid.push((name, set(&pointer, value), "kdf_params_out_of_range"));
        }
    }
    let shape = "invalid_key_state";
    let counter = "counter_out_of_range";
    let version = "unsupported_key_state_version";
    invalid.extend([
        ("not an object", json!([1, "plain", 4]), shape),
        ("null", Value::Null, shape),
        ("version 0", set("/v", json!(0)), version),
        ("version 2", set("/v", json!(2)), version),
        ("version 2 of another shape", json!({ "v": 2 }), version),
        ("no version", without("", "v"), shape),
        ("version as text", set("/v", json!("1")), shape),
        ("unknown mode", set("/mode", json!("Plain")), "unknown_mode"),
        ("no mode", without("", "mode"), shape),
        ("key epoch 0", plain(0), counter),
        ("key epoch 2^53", plain(MAX_COUNTER + 1), counter),
        ("negative key epoch", set("/key_epoch", json!(-1)), shape),
        ("fractional key epoch", set("/key_epoch", json!(1.5)), shape),
        ("no key epoch", without("", "key_epoch"), shape),
        (
            "unknown algorithm",
            set("/kdf/alg", json!("argon2i")),
            "unsupported_kdf",
        ),
        (
            "Argon2 version 0x10",
            set("/kdf/version", json!(16)),
            "unsupported_kdf",
        ),
        ("no kdf", without("", "kdf"), shape),
        ("no salt", without("/kdf", "salt"), shape),
        ("no password_wrap", without("", "password_wrap"), shape),
        ("no recovery_wrap", without("", "recovery_wrap"), shape),
        (
            "Base64 without padding",
            set("/kdf/salt", json!("EBESExQVFhcYGRobHB0eHw")),
            shape,
        ),
        (
            "Base64 with a line break",
            set("/kdf/salt", json!("EBESExQVFhcY\nGRobHB0eHw==")),
            shape,
        ),
        (
            "Base64url",
            set("/kdf/salt", json!("-_-_-_-_-_-_-_-_-_-_-w==")),
            shape,
        ),
        (
            "Base64 with stray bits",
            set("/kdf/salt", json!("EBESExQVFhcYGRobHB0eHx==")),
            shape,
        ),
    ]);
    for (pointer, len) in [
        ("/kdf/salt", 16),
        ("/password_wrap/nonce", 24),
        ("/password_wrap/ct", 48),
        ("/recovery_wrap/nonce", 24),
        ("/recovery_wrap/ct", 48),
    ] {
        let bytes = counting::<64>(0);
        for (name, len) in [("one byte short", len - 1), ("one byte long", len + 1)] {
            let value = json!(STANDARD.encode(&bytes[..len]));
            invalid.push((name, set(pointer, value), shape));
        }
    }
    let valid: Vec<_> = valid
        .into_iter()
        .map(|(name, state)| json!({ "name": name, "key_state": state }))
        .collect();
    let invalid: Vec<_> = invalid
        .into_iter()
        .map(|(name, state, error)| json!({ "name": name, "key_state": state, "error": error }))
        .collect();
    json!({ "valid": valid, "invalid": invalid })
}
