//! Accepting the iPhone's pairing requests while a command runs.

use bluer::agent::{Agent, ReqError};

/// Confirms every pairing request while the command runs, printing the code
/// so it can be checked against the iPhone's. Registered as the default agent
/// because BlueZ sends incoming pairing requests only to that one.
///
/// Refuses every classic Bluetooth profile the paired phone then asks for:
/// the commands here only need the LE link, and accepting audio made iOS
/// play through the laptop.
pub fn agent() -> Agent {
    Agent {
        request_default: true,
        request_confirmation: Some(Box::new(|req| {
            Box::pin(async move {
                println!(
                    "pairing request from {}: code {:06} (should match the iPhone)",
                    req.device, req.passkey
                );
                Ok(())
            })
        })),
        request_authorization: Some(Box::new(|req| {
            Box::pin(async move {
                println!("accepting just-works pairing from {}", req.device);
                Ok(())
            })
        })),
        authorize_service: Some(Box::new(|req| {
            Box::pin(async move {
                println!("refusing service {} from {}", req.service, req.device);
                Err(ReqError::Rejected)
            })
        })),
        ..Default::default()
    }
}
