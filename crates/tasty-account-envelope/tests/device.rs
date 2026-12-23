//! What a device remembers about an account.

use tasty_account_envelope::{
    AccountStatus, DeviceAlert, DeviceRecord, Generation, KeyEpoch, KeyState, Mode, SeenAccount,
    SlotNumber,
};

fn generations(values: [Option<u64>; 3]) -> [Option<Generation>; 3] {
    values.map(|value| value.map(|value| Generation::new(value).unwrap()))
}

fn epoch(value: u64) -> KeyEpoch {
    KeyEpoch::new(value).unwrap()
}

fn seen(mode: Mode, key_epoch: u64, values: [Option<u64>; 3]) -> SeenAccount {
    SeenAccount {
        key_state: Some((mode, epoch(key_epoch))),
        generations: generations(values),
    }
}

const NOTHING: SeenAccount = SeenAccount {
    key_state: None,
    generations: [Some(Generation::ZERO); 3],
};

fn record(mode: Mode) -> DeviceRecord {
    DeviceRecord {
        mode,
        key_epoch: epoch(5),
        generations: generations([Some(8), None, Some(3)]),
    }
}

#[test]
fn a_device_without_a_record_accepts_the_answer() {
    assert_eq!(
        DeviceRecord::check(None, &NOTHING),
        Ok(AccountStatus::Unused)
    );
    assert_eq!(DeviceRecord::update(None, &NOTHING), Ok(None));

    let state = KeyState::Plain {
        key_epoch: epoch(4),
    };
    let first = SeenAccount::new(Some(&state), generations([Some(1), Some(2), None]));
    assert_eq!(
        DeviceRecord::check(None, &first),
        Ok(AccountStatus::FirstSeen)
    );
    let expected = DeviceRecord {
        mode: Mode::Plain,
        key_epoch: epoch(4),
        generations: first.generations,
    };
    assert_eq!(DeviceRecord::update(None, &first), Ok(Some(expected)));
}

#[test]
fn the_record_moves_forward() {
    let record = record(Mode::Encrypted);
    let same = seen(Mode::Encrypted, 5, [Some(8), Some(1), None]);
    assert_eq!(
        DeviceRecord::check(Some(&record), &same),
        Ok(AccountStatus::SameKeys)
    );
    let next = DeviceRecord::update(Some(&record), &same).unwrap().unwrap();
    // A slot that was not asked for keeps its generation.
    assert_eq!(next.generations, generations([Some(8), Some(1), Some(3)]));

    let changed = seen(Mode::Encrypted, 6, [Some(9), Some(2), Some(4)]);
    assert_eq!(
        DeviceRecord::check(Some(&next), &changed),
        Ok(AccountStatus::KeysChanged)
    );
    let next = DeviceRecord::update(Some(&next), &changed)
        .unwrap()
        .unwrap();
    assert_eq!(next.key_epoch, epoch(6));
}

#[test]
fn an_older_state_is_refused() {
    for mode in [Mode::Encrypted, Mode::Plain] {
        let record = record(mode);
        let old_epoch = seen(mode, 4, [Some(9); 3]);
        let alert = DeviceAlert::KeyEpochRollback {
            remembered: epoch(5),
            received: epoch(4),
            mode,
        };
        assert_eq!(DeviceRecord::check(Some(&record), &old_epoch), Err(alert));
        assert_eq!(DeviceRecord::update(Some(&record), &old_epoch), Err(alert));

        let old_slot = seen(mode, 6, [Some(8), Some(0), Some(2)]);
        let alert = DeviceAlert::SlotRollback {
            slot: SlotNumber::Three,
            remembered: Generation::new(3).unwrap(),
            received: Generation::new(2).unwrap(),
            mode,
        };
        assert_eq!(DeviceRecord::check(Some(&record), &old_slot), Err(alert));
    }
}

#[test]
fn a_downgrade_needs_a_confirmation() {
    let encrypted = record(Mode::Encrypted);
    let plain = seen(Mode::Plain, 6, [Some(9), Some(1), Some(4)]);
    let alert = Err(DeviceAlert::PlainDowngrade);
    assert_eq!(DeviceRecord::check(Some(&encrypted), &plain), alert);
    assert_eq!(
        DeviceRecord::update(Some(&encrypted), &plain),
        Err(DeviceAlert::PlainDowngrade)
    );
    let accepted = DeviceRecord::accept_plain(Some(&encrypted), &plain)
        .unwrap()
        .unwrap();
    assert_eq!((accepted.mode, accepted.key_epoch), (Mode::Plain, epoch(6)));

    // An old plain state is reported as old and cannot be confirmed.
    let old = seen(Mode::Plain, 4, [None; 3]);
    assert!(matches!(
        DeviceRecord::check(Some(&encrypted), &old),
        Err(DeviceAlert::KeyEpochRollback {
            mode: Mode::Plain,
            ..
        })
    ));
    assert!(DeviceRecord::accept_plain(Some(&encrypted), &old).is_err());

    // The other direction needs no confirmation.
    let on = seen(Mode::Encrypted, 6, [None; 3]);
    assert_eq!(
        DeviceRecord::check(Some(&record(Mode::Plain)), &on),
        Ok(AccountStatus::KeysChanged)
    );
}

#[test]
fn a_missing_key_state_is_not_a_new_account() {
    for mode in [Mode::Encrypted, Mode::Plain] {
        let record = record(mode);
        let alert = DeviceAlert::KeyStateMissing;
        assert_eq!(DeviceRecord::check(Some(&record), &NOTHING), Err(alert));
        assert_eq!(
            DeviceRecord::accept_plain(Some(&record), &NOTHING),
            Err(alert)
        );
        // The user can have the record forgotten. Then the next save is a first write.
        assert!(alert.can_forget_record());
        assert_eq!(
            DeviceRecord::check(None, &NOTHING),
            Ok(AccountStatus::Unused)
        );
    }
}

#[test]
fn a_downgrade_in_the_same_key_epoch_cannot_be_confirmed() {
    let encrypted = record(Mode::Encrypted);
    let plain = seen(Mode::Plain, 5, [Some(9), Some(1), Some(4)]);
    let alert = DeviceAlert::PlainInSameEpoch;
    assert_eq!(DeviceRecord::check(Some(&encrypted), &plain), Err(alert));
    assert_eq!(DeviceRecord::update(Some(&encrypted), &plain), Err(alert));
    assert_eq!(
        DeviceRecord::accept_plain(Some(&encrypted), &plain),
        Err(alert)
    );
}

#[test]
fn only_an_older_state_lets_the_user_forget_the_record() {
    let record = record(Mode::Encrypted);
    let alert = |seen: &SeenAccount| DeviceRecord::check(Some(&record), seen).unwrap_err();
    for restored in [
        seen(Mode::Encrypted, 4, [Some(7); 3]),
        seen(Mode::Encrypted, 5, [Some(7), None, None]),
    ] {
        assert!(alert(&restored).can_forget_record());
        // Without the record the device sees the account for the first time.
        assert_eq!(
            DeviceRecord::check(None, &restored),
            Ok(AccountStatus::FirstSeen)
        );
        assert!(DeviceRecord::update(None, &restored).unwrap().is_some());
    }
    for refused in [
        seen(Mode::Plain, 5, [None; 3]),
        // Also when a slot is older at the same time.
        seen(Mode::Plain, 5, [Some(7), None, None]),
        seen(Mode::Plain, 6, [None; 3]),
    ] {
        assert!(!alert(&refused).can_forget_record());
    }
}
