//! Tests that need the inside of a session. The others are in `hub_tests.rs`.

use super::*;
use crate::hub_error::NextStep;
use crate::hub_tests::{FailsOnce, Hub, restored};

#[test]
fn an_ended_login_reports_its_own_failure() {
    let ended = |clear_failure| SessionFailure::LoginRequired {
        clear_failure,
        next: NextStep::LogIn,
    };
    let grant = Some((400, String::new(), r#"{"error":"invalid_grant"}"#.into()));
    let hub = Hub::new(vec![grant]);
    let session = restored(&hub, Arc::new(FailsOnce::default()));
    let mut logout = None;
    let first: Result<SettingsOverview, _> = session.call(|core| {
        // The store fails to delete the tokens here.
        let result = core.overview();
        // The Hub client has let go of its lock. A logout on another thread deletes them, before the
        // first call turns its result into an error.
        let other = session.clone();
        let report = std::thread::spawn(move || other.logout()).join().unwrap();
        logout = Some(report);
        result
    });
    assert_eq!(first.unwrap_err(), ended(Some("locked".into())));
    assert_eq!(
        logout,
        Some(LogoutReport {
            clear_failure: None,
            revoke_failure: None,
        })
    );
    // This call deleted nothing.
    assert_eq!(session.overview().unwrap_err(), ended(None));
}
