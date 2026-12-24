use std::sync::Arc;

use tasty_account_envelope as core;

use crate::*;

const ACCOUNT: &str = "00112233-4455-6677-8899-aabbccddeeff";

fn password(text: &str) -> Arc<SharePassword> {
    SharePassword::from_utf8(text.as_bytes().to_vec()).unwrap()
}

fn account(key_state: Option<Arc<KeyState>>, slots: Vec<SlotSnapshot>) -> AccountSnapshot {
    AccountSnapshot {
        account_id: ACCOUNT.into(),
        key_state,
        slots,
    }
}

fn unused() -> AccountSnapshot {
    let slot = SlotSnapshot {
        generation: 0,
        payload: None,
    };
    account(None, vec![slot; 3])
}

/// The account after the change was committed.
fn committed(change: &KeyChange) -> AccountSnapshot {
    let slot = |slot: SlotChange| SlotSnapshot {
        generation: slot.expected_generation + 1,
        payload: slot.payload,
    };
    account(
        Some(change.key_state()),
        change.slots().into_iter().map(slot).collect(),
    )
}

fn context(account: &AccountSnapshot, slot: u8) -> SlotContext {
    SlotContext {
        account_id: ACCOUNT.into(),
        slot,
        key_epoch: account.key_state.as_ref().unwrap().key_epoch(),
        generation: account.slots[usize::from(slot) - 1].generation,
    }
}

fn document(account: &AccountSnapshot, key: SlotKey, slot: u8) -> Result<Vec<u8>, EnvelopeFailure> {
    let payload = account.slots[usize::from(slot) - 1].payload.clone();
    open_slot(key, context(account, slot), payload.unwrap())
}

fn encrypted(key: Arc<DataKey>) -> SlotKey {
    SlotKey::Encrypted { key }
}

#[test]
fn the_password_can_be_set_changed_renewed_and_removed() {
    let first = password("correct horse");
    let mode = NewMode::Encrypted {
        password: first.clone(),
    };
    let change = first_write(unused(), mode, 2, b"doc".to_vec()).unwrap();
    let account = committed(&change);
    let state = change.key_state();
    assert_eq!(
        (state.mode(), state.key_epoch()),
        (AccountMode::Encrypted, 1)
    );
    let slots: Vec<_> = change
        .slots()
        .iter()
        .map(|s| (s.slot, s.expected_generation, s.payload.is_some()))
        .collect();
    assert_eq!(slots, [(1, 0, false), (2, 0, true), (3, 0, false)]);

    // The key survives the way through the storage of the device.
    let stored = change.data_key().unwrap().export_bytes();
    let key = DataKey::from_bytes(stored.clone()).unwrap();
    assert_eq!(document(&account, encrypted(key), 2).unwrap(), b"doc");

    // Both ways to unlock give the same key, also from the JSON of the Hub.
    let read = KeyState::parse(state.json()).unwrap();
    let unlocked = read
        .unlock_with_password(ACCOUNT.into(), first.clone())
        .unwrap();
    assert_eq!(unlocked.export_bytes(), stored);
    let typed = change.recovery_key().unwrap().notation();
    assert_eq!(typed.len(), 33);
    let recovery = RecoveryKey::parse(typed.to_ascii_lowercase()).unwrap();
    let unlocked = read
        .unlock_with_recovery_key(ACCOUNT.into(), recovery)
        .unwrap();
    assert_eq!(unlocked.export_bytes(), stored);
    assert_eq!(
        read.unlock_with_password(ACCOUNT.into(), password("wrong"))
            .unwrap_err(),
        EnvelopeFailure::AuthenticationFailed
    );

    let second = password("battery staple");
    let change = change_password(account, unlocked, second.clone()).unwrap();
    let account = committed(&change);
    assert_ne!(change.data_key().unwrap().export_bytes(), stored);
    assert_eq!(
        renew_recovery_key(account.clone(), first).unwrap_err(),
        EnvelopeFailure::AuthenticationFailed
    );
    let change = renew_recovery_key(account, second).unwrap();
    let account = committed(&change);
    let key = change.data_key().unwrap();
    assert_eq!(
        document(&account, encrypted(key.clone()), 2).unwrap(),
        b"doc"
    );

    let change = disable_password(account, key).unwrap();
    assert!(change.data_key().is_none() && change.recovery_key().is_none());
    let account = committed(&change);
    assert_eq!(document(&account, SlotKey::Plain, 2).unwrap(), b"doc");
    let change = enable_password(account, password("a new password")).unwrap();
    let state = change.key_state();
    assert_eq!(
        (state.mode(), state.key_epoch()),
        (AccountMode::Encrypted, 5)
    );
}

#[test]
fn the_password_can_be_set_before_the_first_save() {
    let change = enable_password(unused(), password("correct horse")).unwrap();
    let state = change.key_state();
    assert_eq!(
        (state.mode(), state.key_epoch()),
        (AccountMode::Encrypted, 1)
    );
    assert!(change.slots().iter().all(|slot| slot.payload.is_none()));
    let unlocked = state
        .unlock_with_recovery_key(ACCOUNT.into(), change.recovery_key().unwrap())
        .unwrap();
    assert_eq!(
        unlocked.export_bytes(),
        change.data_key().unwrap().export_bytes()
    );
}

#[test]
fn a_slot_is_sealed_for_the_next_generation() {
    let key = DataKey::from_bytes(vec![7; 32]).unwrap();
    let read = SlotContext {
        account_id: ACCOUNT.into(),
        slot: 3,
        key_epoch: 4,
        generation: 9,
    };
    let next = next_save(read.clone()).unwrap();
    assert_eq!(next.generation, 10);
    let sealed = seal_slot(encrypted(key.clone()), next.clone(), b"doc".to_vec()).unwrap();
    // The core crate reads the same bytes in the same context.
    let core_context = core::SlotContext {
        account_id: ACCOUNT.parse().unwrap(),
        slot: core::SlotNumber::Three,
        key_epoch: core::KeyEpoch::new(4).unwrap(),
        generation: core::Generation::new(10).unwrap(),
    };
    let core_key = core::DataKey::from_bytes(&[7; 32]);
    assert_eq!(
        core::open_slot(core::SlotKey::Encrypted(&core_key), &core_context, &sealed).unwrap(),
        b"doc"
    );
    assert_eq!(
        open_slot(encrypted(key), read, sealed.clone()),
        Err(EnvelopeFailure::AuthenticationFailed)
    );
    assert_eq!(
        open_slot(SlotKey::Plain, next, sealed),
        Err(EnvelopeFailure::SlotModeMismatch {
            expected: AccountMode::Plain
        })
    );
}

#[test]
fn commits_are_checked_by_content() {
    let change = first_write(unused(), NewMode::Plain, 1, b"doc".to_vec()).unwrap();
    let json = change.key_state().json();
    let sent: Vec<_> = change.slots().into_iter().map(|s| s.payload).collect();
    let check = |json: Option<&str>, slots| change.check_commit(json.map(Into::into), slots);
    assert_eq!(check(Some(&json), sent.clone()), Ok(CommitCheck::Committed));
    let mut other = sent.clone();
    other[2] = Some(b"x".to_vec());
    assert_eq!(check(Some(&json), other), Ok(CommitCheck::NotCommitted));
    assert_eq!(check(None, sent.clone()), Ok(CommitCheck::NotCommitted));
    assert_eq!(
        check(Some(&json), sent[..2].to_vec()),
        Err(EnvelopeFailure::NotThreeSlots)
    );
}

#[test]
fn starting_over_needs_no_key_state() {
    let change = start_over(ACCOUNT.into(), 8, vec![3, 1, 4], NewMode::Plain).unwrap();
    assert_eq!(change.key_state().key_epoch(), 9);
    let slots: Vec<_> = change
        .slots()
        .into_iter()
        .map(|s| (s.expected_generation, s.payload))
        .collect();
    assert_eq!(slots, [(3, None), (1, None), (4, None)]);
    for (epoch, generations, error) in [
        (8, vec![3, 1], EnvelopeFailure::NotThreeSlots),
        (0, vec![3, 1, 4], EnvelopeFailure::CounterOutOfRange),
        (8, vec![3, 1, u64::MAX], EnvelopeFailure::CounterOutOfRange),
    ] {
        let result = start_over(ACCOUNT.into(), epoch, generations, NewMode::Plain);
        assert_eq!(result.unwrap_err(), error);
    }
}

#[test]
fn wrong_input_is_an_error() {
    let mode = || NewMode::Plain;
    let write = |account, slot| first_write(account, mode(), slot, vec![]).unwrap_err();
    assert_eq!(write(unused(), 0), EnvelopeFailure::InvalidSlotNumber);
    assert_eq!(write(unused(), 4), EnvelopeFailure::InvalidSlotNumber);
    let mut account = unused();
    account.account_id = "me".into();
    assert_eq!(write(account, 1), EnvelopeFailure::InvalidAccountId);
    let mut account = unused();
    account.slots.pop();
    assert_eq!(write(account, 1), EnvelopeFailure::NotThreeSlots);
    let mut account = unused();
    account.slots[0].generation = 1;
    assert_eq!(write(account, 1), EnvelopeFailure::NotFirstWrite);

    assert_eq!(
        DataKey::from_bytes(vec![0; 31]).unwrap_err(),
        EnvelopeFailure::WrongDataKeyLength
    );
    assert_eq!(
        SharePassword::from_utf8(vec![0xff]).unwrap_err(),
        EnvelopeFailure::NotUtf8
    );
    assert_eq!(
        RecoveryKey::parse(b"abc".to_vec()).unwrap_err(),
        EnvelopeFailure::InvalidRecoveryKey {
            problem: RecoveryKeyProblem::Length
        }
    );
    // Nine code points, counted after normalization, and ten.
    assert_eq!(
        password("e\u{301}2345678").check_new(),
        Err(EnvelopeFailure::PasswordTooShort)
    );
    let ten = "1234567890";
    assert_eq!(limits().new_password_chars, 10);
    assert_eq!(password(ten).check_new(), Ok(()));
}

#[test]
fn debug_does_not_show_secrets() {
    let key = DataKey::from_bytes(vec![7; 32]).unwrap();
    let text = format!("{:?} {:?}", encrypted(key), password("hunter2"));
    assert!(!text.contains('7') && !text.contains("hunter"), "{text}");
}

#[test]
fn debug_shows_the_length_of_slot_bytes_only() {
    let payload = Some(vec![123; 45]);
    let snapshot = SlotSnapshot {
        generation: 1,
        payload: payload.clone(),
    };
    let change = SlotChange {
        slot: 2,
        expected_generation: 1,
        payload,
    };
    for text in [format!("{snapshot:?}"), format!("{change:?}")] {
        assert!(text.contains("payload_len: Some(45)"), "{text}");
        assert!(!text.contains("123"), "{text}");
    }
}

#[test]
fn error_texts_are_those_of_the_envelope_crate() {
    use core::{Error as E, Mode, RecoveryKeyError as R, SlotNumber};
    for error in [
        E::InvalidAccountId,
        E::InvalidSlotNumber,
        E::CounterOutOfRange,
        E::Truncated,
        E::UnknownMagic,
        E::UnsupportedEnvelopeVersion(2),
        E::SlotModeMismatch {
            expected: Mode::Encrypted,
        },
        E::SlotTooLarge,
        E::DocumentTooLarge,
        E::AuthenticationFailed,
        E::PasswordTooShort,
        E::KdfParamsOutOfRange,
        E::KdfFailed,
        E::RecoveryKey(R::Length),
        E::RecoveryKey(R::UnknownCharacter),
        E::RecoveryKey(R::FirstCharacter),
        E::RecoveryKey(R::Checksum),
        E::KeyStateTooLarge,
        E::InvalidKeyState("kdf"),
        E::UnsupportedKeyStateVersion(3),
        E::UnknownMode,
        E::UnsupportedKdf,
        E::WrongMode {
            actual: Mode::Plain,
        },
        E::NotFirstWrite,
        E::NoKeyState,
        E::Slot {
            slot: SlotNumber::Two,
            source: Box::new(E::Truncated),
        },
        E::Random(core::RandomError),
        E::Cipher,
    ] {
        let text = error.to_string();
        let mirrored = EnvelopeFailure::from(error);
        assert!(!matches!(mirrored, EnvelopeFailure::Other { .. }), "{text}");
        assert_eq!(mirrored.to_string(), text);
    }
}

#[test]
fn what_is_seen_comes_from_the_key_state() {
    let mode = NewMode::Encrypted {
        password: password("correct horse"),
    };
    for (mode, expected) in [
        (mode, AccountMode::Encrypted),
        (NewMode::Plain, AccountMode::Plain),
    ] {
        let change = start_over(ACCOUNT.into(), 6, vec![3, 1, 4], mode).unwrap();
        let generations = vec![Some(4), None, Some(5)];
        assert_eq!(
            seen_account(Some(change.key_state()), generations.clone()),
            SeenAccount {
                key_state: Some(SeenKeyState {
                    mode: expected,
                    key_epoch: 7,
                }),
                generations,
            }
        );
    }
}

fn seen(mode: AccountMode, key_epoch: u64, first: u64) -> SeenAccount {
    SeenAccount {
        key_state: Some(SeenKeyState { mode, key_epoch }),
        generations: vec![Some(first), None, None],
    }
}

#[test]
fn the_device_record_notices_old_and_plain_states() {
    use AccountMode::{Encrypted, Plain};
    let nothing = seen_account(None, vec![None; 3]);
    assert_eq!(
        check_device_record(None, nothing.clone()),
        Ok(AccountStatus::Unused)
    );
    assert_eq!(update_device_record(None, nothing.clone()), Ok(None));
    let record = update_device_record(None, seen(Encrypted, 3, 5))
        .unwrap()
        .unwrap();
    assert_eq!(
        record,
        DeviceRecord {
            mode: Encrypted,
            key_epoch: 3,
            generations: vec![Some(5), None, None],
        }
    );
    let check = |seen| check_device_record(Some(record.clone()), seen);
    assert_eq!(
        check_device_record(None, seen(Encrypted, 3, 5)),
        Ok(AccountStatus::FirstSeen)
    );
    assert_eq!(check(seen(Encrypted, 3, 6)), Ok(AccountStatus::SameKeys));
    assert_eq!(check(seen(Encrypted, 4, 6)), Ok(AccountStatus::KeysChanged));

    let rollback = |remembered, received, mode| DeviceFailure::KeyEpochRollback {
        remembered,
        received,
        mode,
    };
    let slot = DeviceFailure::SlotRollback {
        slot: 1,
        remembered: 5,
        received: 4,
        mode: Encrypted,
    };
    for (seen, failure, can_forget) in [
        (nothing, DeviceFailure::KeyStateMissing, true),
        (seen(Plain, 2, 6), rollback(3, 2, Plain), true),
        (seen(Encrypted, 3, 4), slot, true),
        (seen(Plain, 3, 6), DeviceFailure::PlainInSameEpoch, false),
    ] {
        let error = check(seen.clone()).unwrap_err();
        assert_eq!(error, failure);
        assert_eq!(error.can_forget_record(), can_forget);
        let core_error = core::DeviceRecord::check(
            Some(&core::DeviceRecord {
                mode: core::Mode::Encrypted,
                key_epoch: core::KeyEpoch::new(3).unwrap(),
                generations: [Some(core::Generation::new(5).unwrap()), None, None],
            }),
            &core::SeenAccount {
                key_state: seen.key_state.map(|state| {
                    let epoch = core::KeyEpoch::new(state.key_epoch).unwrap();
                    (state.mode.into(), epoch)
                }),
                generations: [
                    seen.generations[0].map(|g| core::Generation::new(g).unwrap()),
                    None,
                    None,
                ],
            },
        )
        .unwrap_err();
        assert_eq!(error.to_string(), core_error.to_string());
    }

    // A password turned off elsewhere is taken over without a question.
    let off = seen(Plain, 4, 6);
    assert_eq!(check(off.clone()), Ok(AccountStatus::PasswordTurnedOff));
    let accepted = update_device_record(Some(record.clone()), off.clone()).unwrap();
    assert_eq!(
        accepted,
        Some(DeviceRecord {
            mode: Plain,
            key_epoch: 4,
            generations: vec![Some(6), None, None],
        })
    );
    assert_eq!(
        check_device_record(accepted, off),
        Ok(AccountStatus::SameKeys)
    );
    assert_eq!(
        update_device_record(Some(record.clone()), seen(Plain, 3, 6)),
        Err(DeviceFailure::PlainInSameEpoch)
    );

    let mut broken = record;
    broken.generations.pop();
    let error = check_device_record(Some(broken), seen(Plain, 3, 6)).unwrap_err();
    assert_eq!(
        error,
        DeviceFailure::InvalidInput {
            failure: EnvelopeFailure::NotThreeSlots
        }
    );
    assert!(!error.can_forget_record());
}
