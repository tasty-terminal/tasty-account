//! Changes of the key state, the commit check and the limits of a slot.

use tasty_account_envelope::{
    AccountId, AccountSnapshot, AccountStatus, CommitCheck, DataKey, DeviceRecord, Error,
    Generation, KeyChange, KeyEpoch, KeyState, MAX_COUNTER, MAX_DOCUMENT_LEN, MAX_KEY_STATE_LEN,
    MAX_SLOT_LEN, Mode, NewMode, OsRandom, Password, RandomError, RandomSource, RecoveryKey,
    SeenAccount, SlotContext, SlotKey, SlotNumber, SlotSnapshot, change_password, disable_password,
    enable_password, first_write, open_slot, renew_recovery_key, seal_slot, start_over,
};

const ACCOUNT: AccountId = AccountId::from_bytes([7; 16]);
const DOCUMENT: &[u8] = b"not even TOML \xff";

fn generation(value: u64) -> Generation {
    Generation::new(value).unwrap()
}

fn epoch(value: u64) -> KeyEpoch {
    KeyEpoch::new(value).unwrap()
}

fn password() -> Password {
    Password::new("correct horse")
}

/// The Hub: applies a change and hands out the account.
struct Hub {
    key_state: Option<KeyState>,
    slots: [(Generation, Option<Vec<u8>>); 3],
}

impl Hub {
    fn new() -> Self {
        Self {
            key_state: None,
            slots: std::array::from_fn(|_| (Generation::ZERO, None)),
        }
    }

    fn snapshot(&self) -> AccountSnapshot<'_> {
        AccountSnapshot {
            account_id: ACCOUNT,
            key_state: self.key_state.as_ref(),
            slots: self
                .slots
                .each_ref()
                .map(|(generation, payload)| SlotSnapshot {
                    generation: *generation,
                    payload: payload.as_deref(),
                }),
        }
    }

    fn commit(&mut self, change: &KeyChange) {
        let next = match &self.key_state {
            Some(state) => state.key_epoch().next().unwrap(),
            None => KeyEpoch::FIRST,
        };
        assert_eq!(change.key_state.key_epoch(), next);
        // Through the JSON, as the Hub would keep it.
        self.key_state = Some(KeyState::from_json(&change.key_state.to_json()).unwrap());
        for ((slot, number), change) in self
            .slots
            .iter_mut()
            .zip(SlotNumber::ALL)
            .zip(&change.slots)
        {
            assert_eq!(change.slot, number);
            assert_eq!(change.expected_generation, slot.0);
            *slot = (slot.0.next().unwrap(), change.payload.clone());
        }
    }

    fn save(&mut self, key: SlotKey<'_>, slot: SlotNumber, document: &[u8]) {
        let index = usize::from(slot.get()) - 1;
        let context = self.context(slot).next_save().unwrap();
        let bytes = seal_slot(key, &context, document, &mut OsRandom).unwrap();
        self.slots[index] = (context.generation, Some(bytes));
    }

    fn context(&self, slot: SlotNumber) -> SlotContext {
        SlotContext {
            account_id: ACCOUNT,
            slot,
            key_epoch: self.key_state.as_ref().unwrap().key_epoch(),
            generation: self.slots[usize::from(slot.get()) - 1].0,
        }
    }

    fn documents(&self, key: SlotKey<'_>) -> [Option<Vec<u8>>; 3] {
        SlotNumber::ALL.map(|slot| {
            let bytes = self.slots[usize::from(slot.get()) - 1].1.as_ref()?;
            Some(open_slot(key, &self.context(slot), bytes).unwrap())
        })
    }

    fn seen(&self) -> SeenAccount {
        let generations = self
            .slots
            .each_ref()
            .map(|(generation, _)| Some(*generation));
        SeenAccount::new(self.key_state.as_ref(), generations)
    }

    fn check(&self, change: &KeyChange) -> CommitCheck {
        let json = self.key_state.as_ref().map(KeyState::to_json);
        let slots = self.slots.each_ref().map(|(_, payload)| payload.as_deref());
        change.check_commit(json.as_deref(), slots).unwrap()
    }
}

fn data_key(change: &KeyChange) -> &DataKey {
    &change.keys.as_ref().unwrap().data_key
}

fn recovery_key(change: &KeyChange) -> &RecoveryKey {
    &change.keys.as_ref().unwrap().recovery_key
}

/// An encrypted account with a document in slot 2 and another one in slot 3.
fn encrypted() -> (Hub, KeyChange) {
    let mut hub = Hub::new();
    let password = password();
    let mode = NewMode::Encrypted(&password);
    let first = first_write(
        &hub.snapshot(),
        mode,
        SlotNumber::Two,
        DOCUMENT,
        &mut OsRandom,
    )
    .unwrap();
    hub.commit(&first);
    hub.save(
        SlotKey::Encrypted(data_key(&first)),
        SlotNumber::Three,
        b"three",
    );
    (hub, first)
}

fn contents() -> [Option<Vec<u8>>; 3] {
    [None, Some(DOCUMENT.to_vec()), Some(b"three".to_vec())]
}

fn unlock(hub: &Hub, password: &Password) -> Result<DataKey, Error> {
    let state = hub.key_state.as_ref().unwrap();
    state.unlock_with_password(&ACCOUNT, password)
}

fn recover(hub: &Hub, key: &RecoveryKey) -> Result<DataKey, Error> {
    let state = hub.key_state.as_ref().unwrap();
    state.unlock_with_recovery_key(&ACCOUNT, key)
}

fn assert_wrong(result: Result<DataKey, Error>) {
    assert_eq!(result.unwrap_err(), Error::AuthenticationFailed);
}

#[test]
fn encrypted_first_write() {
    let (hub, first) = encrypted();
    assert_eq!(first.key_state.key_epoch(), KeyEpoch::FIRST);
    let key = unlock(&hub, &password()).unwrap();
    assert_eq!(key.as_bytes(), data_key(&first).as_bytes());
    let same = recover(&hub, recovery_key(&first)).unwrap();
    assert_eq!(key.as_bytes(), same.as_bytes());
    assert_eq!(hub.documents(SlotKey::Encrypted(&key)), contents());

    // A second first write is refused, also when only the key state is gone.
    let snapshot = hub.snapshot();
    let again = |account: &AccountSnapshot<'_>| {
        first_write(account, NewMode::Plain, SlotNumber::One, b"", &mut OsRandom).unwrap_err()
    };
    assert_eq!(again(&snapshot), Error::NotFirstWrite);
    let without_state = AccountSnapshot {
        key_state: None,
        ..snapshot
    };
    assert_eq!(again(&without_state), Error::NotFirstWrite);
}

#[test]
fn turning_the_password_on_and_off() {
    let mut hub = Hub::new();
    let first = first_write(
        &hub.snapshot(),
        NewMode::Plain,
        SlotNumber::Two,
        DOCUMENT,
        &mut OsRandom,
    )
    .unwrap();
    assert!(first.keys.is_none());
    hub.commit(&first);
    hub.save(SlotKey::Plain, SlotNumber::Three, b"three");
    assert_eq!(hub.documents(SlotKey::Plain), contents());

    let on = enable_password(&hub.snapshot(), &password(), &mut OsRandom).unwrap();
    hub.commit(&on);
    let key = unlock(&hub, &password()).unwrap();
    assert_eq!(hub.documents(SlotKey::Encrypted(&key)), contents());

    let off = disable_password(&hub.snapshot(), &key).unwrap();
    assert!(off.keys.is_none());
    hub.commit(&off);
    assert_eq!(hub.key_state.as_ref().unwrap().mode(), Mode::Plain);
    assert_eq!(hub.key_state.as_ref().unwrap().key_epoch(), epoch(3));
    assert_eq!(hub.documents(SlotKey::Plain), contents());
}

#[test]
fn the_password_can_be_turned_on_before_the_first_save() {
    let mut hub = Hub::new();
    let short = enable_password(&hub.snapshot(), &Password::new("too short"), &mut OsRandom);
    assert_eq!(short.unwrap_err(), Error::PasswordTooShort);

    let on = enable_password(&hub.snapshot(), &password(), &mut OsRandom).unwrap();
    let theirs = enable_password(&hub.snapshot(), &password(), &mut OsRandom).unwrap();
    assert_eq!(hub.check(&on), CommitCheck::NotCommitted);
    hub.commit(&on);
    assert_eq!(hub.check(&on), CommitCheck::Committed);
    assert_eq!(hub.check(&theirs), CommitCheck::NotCommitted);

    let state = hub.key_state.as_ref().unwrap();
    assert_eq!(
        (state.mode(), state.key_epoch()),
        (Mode::Encrypted, KeyEpoch::FIRST)
    );
    assert_eq!(
        hub.slots,
        std::array::from_fn(|_| (generation(1), None::<Vec<u8>>))
    );
    let key = unlock(&hub, &password()).unwrap();
    assert_eq!(key.as_bytes(), data_key(&on).as_bytes());
    let recovered = recover(&hub, recovery_key(&on)).unwrap();
    assert_eq!(key.as_bytes(), recovered.as_bytes());

    let key = SlotKey::Encrypted(data_key(&on));
    hub.save(key, SlotNumber::Two, DOCUMENT);
    assert_eq!(hub.documents(key), [None, Some(DOCUMENT.to_vec()), None]);
}

#[test]
fn a_device_follows_a_password_turned_off_and_on_elsewhere() {
    let (mut hub, first) = encrypted();
    let old_key = data_key(&first);
    let record = DeviceRecord::update(None, &hub.seen()).unwrap().unwrap();

    // Another device turns the password off. This one takes it over without a question.
    let off = disable_password(&hub.snapshot(), old_key).unwrap();
    hub.commit(&off);
    let status = DeviceRecord::check(Some(&record), &hub.seen()).unwrap();
    assert_eq!(status, AccountStatus::PasswordTurnedOff);
    let record = DeviceRecord::update(Some(&record), &hub.seen())
        .unwrap()
        .unwrap();
    assert_eq!((record.mode, record.key_epoch), (Mode::Plain, epoch(2)));
    assert_eq!(hub.documents(SlotKey::Plain), contents());

    // Its next save is plain.
    hub.save(SlotKey::Plain, SlotNumber::One, b"one");
    let bytes = hub.slots[0].1.as_deref().unwrap();
    assert_eq!(bytes, b"TSP1\x01one");
    let record = DeviceRecord::update(Some(&record), &hub.seen())
        .unwrap()
        .unwrap();

    // The password is turned on again, with new keys.
    let on = enable_password(&hub.snapshot(), &password(), &mut OsRandom).unwrap();
    hub.commit(&on);
    let status = DeviceRecord::check(Some(&record), &hub.seen()).unwrap();
    assert_eq!(status, AccountStatus::KeysChanged);
    let record = DeviceRecord::update(Some(&record), &hub.seen())
        .unwrap()
        .unwrap();
    assert_eq!((record.mode, record.key_epoch), (Mode::Encrypted, epoch(3)));
    let key = unlock(&hub, &password()).unwrap();
    assert_ne!(key.as_bytes(), old_key.as_bytes());
    let mut expected = contents();
    expected[0] = Some(b"one".to_vec());
    assert_eq!(hub.documents(SlotKey::Encrypted(&key)), expected);
    hub.save(SlotKey::Encrypted(&key), SlotNumber::One, b"again");
    let status = DeviceRecord::check(Some(&record), &hub.seen()).unwrap();
    assert_eq!(status, AccountStatus::SameKeys);
}

#[test]
fn changing_the_password_replaces_every_key() {
    let (mut hub, first) = encrypted();
    let new = Password::new("battery staple");
    let change = change_password(&hub.snapshot(), data_key(&first), &new, &mut OsRandom).unwrap();
    hub.commit(&change);
    assert_wrong(unlock(&hub, &password()));
    assert_wrong(recover(&hub, recovery_key(&first)));
    let key = unlock(&hub, &new).unwrap();
    assert_ne!(key.as_bytes(), data_key(&first).as_bytes());
    assert_eq!(hub.documents(SlotKey::Encrypted(&key)), contents());

    // The password is forgotten: the recovery key opens the account and a new password is set.
    let key = recover(&hub, recovery_key(&change)).unwrap();
    let newest = Password::new("one more password");
    let change = change_password(&hub.snapshot(), &key, &newest, &mut OsRandom).unwrap();
    hub.commit(&change);
    let key = unlock(&hub, &newest).unwrap();
    assert_eq!(hub.documents(SlotKey::Encrypted(&key)), contents());
}

#[test]
fn renewing_the_recovery_key_keeps_the_password() {
    let (mut hub, first) = encrypted();
    let wrong = renew_recovery_key(
        &hub.snapshot(),
        &Password::new("wrong password"),
        &mut OsRandom,
    );
    assert_eq!(wrong.unwrap_err(), Error::AuthenticationFailed);
    let change = renew_recovery_key(&hub.snapshot(), &password(), &mut OsRandom).unwrap();
    hub.commit(&change);
    assert_wrong(recover(&hub, recovery_key(&first)));
    let key = recover(&hub, recovery_key(&change)).unwrap();
    assert_ne!(key.as_bytes(), data_key(&first).as_bytes());
    assert_eq!(
        unlock(&hub, &password()).unwrap().as_bytes(),
        key.as_bytes()
    );
    assert_eq!(hub.documents(SlotKey::Encrypted(&key)), contents());
}

#[test]
fn starting_over_empties_the_slots_without_opening_them() {
    let (mut hub, _) = encrypted();
    hub.slots[1].1 = Some(b"damaged".to_vec());
    for encrypt in [false, true] {
        let password = password();
        let mode = if encrypt {
            NewMode::Encrypted(&password)
        } else {
            NewMode::Plain
        };
        let current = hub.key_state.as_ref().unwrap().key_epoch();
        let generations = hub.slots.each_ref().map(|(generation, _)| *generation);
        let change = start_over(ACCOUNT, current, generations, mode, &mut OsRandom).unwrap();
        assert!(change.slots.iter().all(|slot| slot.payload.is_none()));
        assert_eq!(change.keys.is_some(), encrypt);
        hub.commit(&change);
    }
    unlock(&hub, &password()).unwrap();
}

#[test]
fn a_change_stops_at_a_slot_that_does_not_open() {
    let (mut hub, first) = encrypted();
    hub.slots[2].1.as_mut().unwrap()[40] ^= 1;
    let error = Error::Slot {
        slot: SlotNumber::Three,
        source: Box::new(Error::AuthenticationFailed),
    };
    let key = data_key(&first);
    let account = hub.snapshot();
    assert_eq!(disable_password(&account, key).unwrap_err(), error);
    let change = change_password(&account, key, &password(), &mut OsRandom);
    assert_eq!(change.unwrap_err(), error);
    let change = renew_recovery_key(&account, &password(), &mut OsRandom);
    assert_eq!(change.unwrap_err(), error);

    // A plain slot in an encrypted account is refused as well.
    hub.slots[2].1 = Some(b"TSP1\x01three".to_vec());
    let error = disable_password(&hub.snapshot(), key).unwrap_err();
    let Error::Slot { source, .. } = error else {
        panic!("{error:?}")
    };
    assert!(matches!(*source, Error::SlotModeMismatch { .. }));
}

#[test]
fn changes_check_the_mode_and_the_new_password() {
    let (hub, first) = encrypted();
    let account = hub.snapshot();
    let short = Password::new("too short");
    let actual = Mode::Encrypted;
    let on = enable_password(&account, &password(), &mut OsRandom);
    assert_eq!(on.unwrap_err(), Error::WrongMode { actual });
    let change = change_password(&account, data_key(&first), &short, &mut OsRandom);
    assert_eq!(change.unwrap_err(), Error::PasswordTooShort);

    let state = KeyState::Plain {
        key_epoch: KeyEpoch::FIRST,
    };
    let slots = [SlotSnapshot {
        generation: generation(1),
        payload: None,
    }; 3];
    let plain = AccountSnapshot {
        account_id: ACCOUNT,
        key_state: Some(&state),
        slots,
    };
    let actual = Mode::Plain;
    let off = disable_password(&plain, data_key(&first));
    assert_eq!(off.unwrap_err(), Error::WrongMode { actual });
    let renew = renew_recovery_key(&plain, &password(), &mut OsRandom);
    assert_eq!(renew.unwrap_err(), Error::WrongMode { actual });
    let on = enable_password(&plain, &short, &mut OsRandom);
    assert_eq!(on.unwrap_err(), Error::PasswordTooShort);

    let unknown = AccountSnapshot {
        key_state: None,
        ..plain
    };
    let on = enable_password(&unknown, &password(), &mut OsRandom);
    assert_eq!(on.unwrap_err(), Error::NoKeyState);
    // Contents at generation 0 do not fit together either.
    let mut filled = unknown;
    filled.slots = [SlotSnapshot {
        generation: Generation::ZERO,
        payload: None,
    }; 3];
    filled.slots[2].payload = Some(b"TSP1\x01three");
    let on = enable_password(&filled, &password(), &mut OsRandom);
    assert_eq!(on.unwrap_err(), Error::NoKeyState);
}

#[test]
fn counters_do_not_run_over() {
    let last = generation(MAX_COUNTER);
    let over = |epoch, generations| {
        start_over(ACCOUNT, epoch, generations, NewMode::Plain, &mut OsRandom).map(|_| ())
    };
    let zero = Generation::ZERO;
    assert_eq!(over(epoch(MAX_COUNTER - 1), [zero; 3]), Ok(()));
    let error = Err(Error::CounterOutOfRange);
    assert_eq!(over(epoch(MAX_COUNTER), [zero; 3]), error);
    assert_eq!(over(epoch(1), [zero, zero, last]), error);
    assert_eq!(KeyEpoch::new(0), Err(Error::CounterOutOfRange));
    assert_eq!(
        Generation::new(MAX_COUNTER + 1),
        Err(Error::CounterOutOfRange)
    );
}

#[test]
fn failing_random_numbers_are_an_error() {
    struct Broken;
    impl RandomSource for Broken {
        fn fill(&mut self, _: &mut [u8]) -> Result<(), RandomError> {
            Err(RandomError)
        }
    }
    let generations = [generation(1); 3];
    let password = password();
    let mode = NewMode::Encrypted(&password);
    let change = start_over(ACCOUNT, epoch(1), generations, mode, &mut Broken);
    assert_eq!(change.unwrap_err(), Error::Random(RandomError));
}

#[test]
fn encrypted_commit_is_decided_by_the_key_state() {
    let (mut hub, first) = encrypted();
    let new = Password::new("battery staple");
    let key = data_key(&first);
    let mine = change_password(&hub.snapshot(), key, &new, &mut OsRandom).unwrap();
    let theirs = change_password(&hub.snapshot(), key, &new, &mut OsRandom).unwrap();
    assert_eq!(hub.check(&mine), CommitCheck::NotCommitted);

    hub.commit(&mine);
    assert_eq!(hub.check(&mine), CommitCheck::Committed);
    // The same new epoch and generations, but not this change.
    assert_eq!(hub.check(&theirs), CommitCheck::NotCommitted);
    // Another device saves a slot after the commit.
    hub.save(
        SlotKey::Encrypted(data_key(&mine)),
        SlotNumber::One,
        b"later",
    );
    assert_eq!(hub.check(&mine), CommitCheck::Committed);

    // The order of the keys and white space do not matter; an unreadable answer is an error.
    let json: serde_json::Value = serde_json::from_str(&mine.key_state.to_json()).unwrap();
    let pretty = serde_json::to_string_pretty(&json).unwrap();
    let check = |json| mine.check_commit(json, [None; 3]);
    assert_eq!(check(Some(&pretty)), Ok(CommitCheck::Committed));
    assert_eq!(check(None), Ok(CommitCheck::NotCommitted));
    assert!(check(Some("{")).is_err());
}

#[test]
fn plain_commit_also_needs_the_same_slots() {
    let (mut hub, first) = encrypted();
    let off = disable_password(&hub.snapshot(), data_key(&first)).unwrap();
    hub.commit(&off);
    assert_eq!(hub.check(&off), CommitCheck::Committed);
    // Another device won with the same key state and other contents.
    let saved = hub.slots[1].1.replace(b"TSP1\x01other".to_vec());
    assert_eq!(hub.check(&off), CommitCheck::NotCommitted);
    hub.slots[1].1 = None;
    assert_eq!(hub.check(&off), CommitCheck::NotCommitted);
    hub.slots[1].1 = saved;
    assert_eq!(hub.check(&off), CommitCheck::Committed);
}

#[test]
fn slot_size_limits() {
    let key = DataKey::from_bytes(&[1; 32]);
    let context = SlotContext {
        account_id: ACCOUNT,
        slot: SlotNumber::One,
        key_epoch: epoch(1),
        generation: generation(1),
    };
    let mut document = vec![b'#'; MAX_DOCUMENT_LEN];
    for (key, overhead) in [(SlotKey::Encrypted(&key), 45), (SlotKey::Plain, 5)] {
        let mut bytes = seal_slot(key, &context, &document, &mut OsRandom).unwrap();
        assert_eq!(bytes.len(), MAX_DOCUMENT_LEN + overhead);
        assert!(open_slot(key, &context, &bytes).unwrap() == document);
        bytes.push(0);
        assert_eq!(
            open_slot(key, &context, &bytes),
            Err(Error::DocumentTooLarge)
        );
        bytes.resize(MAX_SLOT_LEN, 0);
        assert_eq!(
            open_slot(key, &context, &bytes),
            Err(Error::DocumentTooLarge)
        );
        bytes.push(0);
        assert_eq!(open_slot(key, &context, &bytes), Err(Error::SlotTooLarge));
    }
    document.push(b'#');
    for key in [SlotKey::Encrypted(&key), SlotKey::Plain] {
        let sealed = seal_slot(key, &context, &document, &mut OsRandom);
        assert_eq!(sealed, Err(Error::DocumentTooLarge));
    }
}

#[test]
fn every_save_uses_a_new_nonce() {
    let (hub, first) = encrypted();
    let key = SlotKey::Encrypted(data_key(&first));
    let context = hub.context(SlotNumber::One);
    let seal = || seal_slot(key, &context, DOCUMENT, &mut OsRandom).unwrap();
    assert_ne!(seal()[5..29], seal()[5..29]);
}

#[test]
fn key_state_size_limit() {
    let json = r#"{"v":1,"mode":"plain","key_epoch":1}"#;
    let padded = |len: usize| json.to_owned() + &" ".repeat(len - json.len());
    assert!(KeyState::from_json(&padded(MAX_KEY_STATE_LEN)).is_ok());
    assert_eq!(
        KeyState::from_json(&padded(MAX_KEY_STATE_LEN + 1)),
        Err(Error::KeyStateTooLarge)
    );
}

#[test]
fn account_id_notation() {
    let id: AccountId = "00112233-4455-6677-8899-AAbbccddeeff".parse().unwrap();
    let bytes = [
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ];
    assert_eq!(id.as_bytes(), &bytes);
    for wrong in [
        "",
        "00112233445566778899aabbccddeeff",
        "00112233-4455-6677-8899-aabbccddeef",
        "00112233-4455-6677-8899-aabbccddeefg",
        "001122334-455-6677-8899-aabbccddeeff",
        "{0112233-4455-6677-8899-aabbccddeef}",
    ] {
        assert_eq!(wrong.parse::<AccountId>(), Err(Error::InvalidAccountId));
    }
}

#[test]
fn debug_output_has_no_secrets() {
    let (_, first) = encrypted();
    let shown = format!("{:?}", first.keys);
    assert_eq!(
        shown,
        "Some(NewKeys { data_key: DataKey(..), recovery_key: RecoveryKey(..) })"
    );
}

#[test]
fn commit_check_has_the_key_state_size_limit() {
    let password = password();
    for mode in [NewMode::Encrypted(&password), NewMode::Plain] {
        let generations = [generation(1); 3];
        let change = start_over(ACCOUNT, epoch(1), generations, mode, &mut OsRandom).unwrap();
        let json = change.key_state.to_json();
        // The same JSON value, with white space inside the object.
        let padded =
            |len: usize| json.replacen('{', &format!("{{{}", " ".repeat(len - json.len())), 1);
        let check = |len| {
            let json = padded(len);
            assert_eq!(json.len(), len);
            change.check_commit(Some(&json), [None; 3])
        };
        assert_eq!(check(MAX_KEY_STATE_LEN), Ok(CommitCheck::Committed));
        assert_eq!(check(MAX_KEY_STATE_LEN + 1), Err(Error::KeyStateTooLarge));
    }
}
