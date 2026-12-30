//! The conversation that takes a fresh connection to a dash that takes
//! screens and reports buttons (`docs/protocol.md`, "Connection sequence").
//!
//! No I/O: a [`Session`] says what to do next as a [`Step`], the caller does
//! it with whatever Bluetooth it has, and hands back an [`Answer`].

use alloc::vec::{self, Vec};
use rsa::rand_core::TryCryptoRng;

use crate::assignment::{self, setup_writes};
use crate::gatt::{assignment as assign, data, security, vehicle};
use crate::inbound::assignment_result;
use crate::screen::capability;
use crate::security::{KeyExchange, SessionKey, is_secured};

/// The one thing to do next, on the characteristics named by UUID.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Answer with [`Answer::Value`], or [`Answer::Failed`].
    Read(u128),
    /// Without response where the characteristic allows that: the dash
    /// refuses a write with response there.
    Write(u128, Vec<u8>),
    /// Turn on notifications.
    Subscribe(u128),
    /// Write, then answer with the next notification from the same
    /// characteristic, or [`Answer::Failed`] if none comes.
    Ask(u128, Vec<u8>),
    /// Make a [`KeyExchange`]. Slow, so not done in here; giving one to
    /// [`Session::new`] avoids this step.
    MakeKeys,
    /// The dash gave us a new key: keep it for the next connection.
    Save(SessionKey),
    /// The dash accepted our key; what follows is setup.
    Secured,
    /// Over. Send screens and listen for buttons.
    Ready(Ready),
}

/// How the last [`Step`] went.
pub enum Answer<'a> {
    Done,
    Value(&'a [u8]),
    /// The dash refused, or did not answer in time. A lost connection is for
    /// the caller to handle, by dropping the session.
    Failed,
    Keys(KeyExchange),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ready {
    /// The [`capability`] bits.
    pub capability: u8,
    /// Buttons and colours the dash refused, and those it did not answer.
    pub refused: usize,
    pub unanswered: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The dash holds a key and we have none: only its rider can clear it.
    HeldByAnother,
    /// A step that has to work failed.
    NoAnswer,
    Exchange(crate::Error),
    Validation(crate::Error),
    /// The answer does not fit the step.
    OutOfOrder,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::HeldByAnother => f.write_str(
                "the dash holds another device's key: \
                 use General → \"Reset Bluetooth pairing\" on the dash",
            ),
            Error::NoAnswer => f.write_str("the dash did not answer"),
            Error::Exchange(e) => write!(f, "key exchange: {e}"),
            Error::Validation(e) => write!(f, "validation: {e}"),
            Error::OutOfOrder => f.write_str("answer does not fit the step"),
        }
    }
}

impl core::error::Error for Error {}

/// The notifications to turn on, in order.
const SUBSCRIPTIONS: [u128; 3] = [assign::CONTROL, data::FUNCTION_SOURCE, data::CONTROL_POINT];

/// The step last handed out.
enum State {
    Status,
    MakeKeys,
    Request(KeyExchange),
    Reply(KeyExchange),
    Save(SessionKey),
    Validate(SessionKey),
    Validated(SessionKey),
    Secured,
    Capability,
    Subscribe(usize),
    Assign(vec::IntoIter<Vec<u8>>),
    End,
    Over,
}

pub struct Session {
    state: State,
    saved: Option<SessionKey>,
    exchange: Option<KeyExchange>,
    colors: bool,
    ready: Ready,
}

impl Session {
    /// `saved` is the key kept from an earlier connection to this dash, and
    /// `exchange` a key pair made ahead for a dash that has none. `colors`
    /// also registers our colours. Returns the first step.
    pub fn new(
        saved: Option<SessionKey>,
        exchange: Option<KeyExchange>,
        colors: bool,
    ) -> (Self, Step) {
        let session = Self {
            state: State::Status,
            saved,
            exchange,
            colors,
            ready: Ready {
                capability: 0,
                refused: 0,
                unanswered: 0,
            },
        };
        (session, Step::Read(security::STATUS))
    }

    /// Take in how the last step went. After an error the session is over.
    pub fn answer<R: TryCryptoRng + ?Sized>(
        &mut self,
        rng: &mut R,
        answer: Answer<'_>,
    ) -> Result<Step, Error> {
        let state = core::mem::replace(&mut self.state, State::Over);
        let (state, step) = match (state, answer) {
            (State::Status, Answer::Value(status)) => {
                if is_secured(status) {
                    validate(self.saved.take().ok_or(Error::HeldByAnother)?)
                } else if let Some(exchange) = self.exchange.take() {
                    request(exchange)
                } else {
                    (State::MakeKeys, Step::MakeKeys)
                }
            }
            (State::MakeKeys, Answer::Keys(exchange)) => request(exchange),
            (State::Request(exchange), Answer::Done) => {
                (State::Reply(exchange), Step::Read(security::DATA_SOURCE))
            }
            (State::Reply(exchange), Answer::Value(reply)) => {
                let key = exchange.session_key(rng, reply).map_err(Error::Exchange)?;
                (State::Save(key.clone()), Step::Save(key))
            }
            (State::Save(key), Answer::Done) => validate(key),
            (State::Validate(key), Answer::Done) => {
                (State::Validated(key), Step::Read(security::DATA_SOURCE))
            }
            (State::Validated(key), Answer::Value(reply)) => {
                key.validation_result(reply).map_err(Error::Validation)?;
                (State::Secured, Step::Secured)
            }
            (State::Secured, Answer::Done) => {
                (State::Capability, Step::Read(vehicle::DISPLAY_CAPABILITY))
            }
            (State::Capability, Answer::Value(value)) => {
                self.ready.capability = value.first().copied().unwrap_or_default();
                self.subscribe(0)
            }
            // Every dash we know of has screens.
            (State::Capability, Answer::Failed) => {
                self.ready.capability = capability::SCREEN;
                self.subscribe(0)
            }
            (State::Subscribe(at), Answer::Done) => self.subscribe(at + 1),
            (State::Assign(rest), Answer::Value(result)) => {
                match assignment_result(result) {
                    Ok(result) if result.ok() => {}
                    _ => self.ready.refused += 1,
                }
                self.assign(rest)
            }
            (State::Assign(rest), Answer::Failed) => {
                self.ready.unanswered += 1;
                self.assign(rest)
            }
            (State::End, Answer::Done) => (State::Over, Step::Ready(self.ready)),
            (_, Answer::Failed) => return Err(Error::NoAnswer),
            _ => return Err(Error::OutOfOrder),
        };
        self.state = state;
        Ok(step)
    }

    fn subscribe(&self, at: usize) -> (State, Step) {
        match SUBSCRIPTIONS.get(at) {
            Some(uuid) => (State::Subscribe(at), Step::Subscribe(*uuid)),
            None => self.assign(setup_writes(self.colors).into_iter()),
        }
    }

    fn assign(&self, mut rest: vec::IntoIter<Vec<u8>>) -> (State, Step) {
        match rest.next() {
            Some(write) => (State::Assign(rest), Step::Ask(assign::CONTROL, write)),
            // The dash answers this one with nothing.
            None => (
                State::End,
                Step::Write(assign::CONTROL, assignment::END.to_vec()),
            ),
        }
    }
}

fn request(exchange: KeyExchange) -> (State, Step) {
    let write = exchange.request();
    (
        State::Request(exchange),
        Step::Write(security::CONTROL_POINT, write),
    )
}

fn validate(key: SessionKey) -> (State, Step) {
    let write = key.validation_request();
    (
        State::Validate(key),
        Step::Write(security::CONTROL_POINT, write),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash;
    use alloc::vec;

    /// A dash at the other end, made of the simulator's answers.
    #[derive(Default)]
    struct Fake {
        key: Option<SessionKey>,
        reply: Vec<u8>,
        /// What it saw, in order.
        writes: Vec<(u128, Vec<u8>)>,
        subscribed: Vec<u128>,
        saved: Option<SessionKey>,
        secured: bool,
        made_keys: bool,
        no_capability: bool,
        /// Which assignments, counted from 0, it refuses and ignores.
        refuses: Option<usize>,
        ignores: Option<usize>,
        asked: usize,
    }

    impl Fake {
        fn holding(key: &SessionKey) -> Self {
            Self {
                key: Some(key.clone()),
                ..Self::default()
            }
        }

        fn serve(
            &mut self,
            saved: Option<SessionKey>,
            exchange: Option<KeyExchange>,
        ) -> Result<Ready, Error> {
            let rng = &mut rand::rng();
            let (mut session, mut step) = Session::new(saved, exchange, true);
            loop {
                let value;
                let answer = match step {
                    Step::Read(security::STATUS) => {
                        value = dash::security_status(self.key.is_some()).to_vec();
                        Answer::Value(&value)
                    }
                    Step::Read(security::DATA_SOURCE) => Answer::Value(&self.reply),
                    Step::Read(vehicle::DISPLAY_CAPABILITY) if self.no_capability => Answer::Failed,
                    Step::Read(vehicle::DISPLAY_CAPABILITY) => Answer::Value(&[7]),
                    Step::Read(other) => panic!("read {other:x}"),
                    Step::Write(security::CONTROL_POINT, write) => {
                        if let Some(key) = &self.key {
                            self.reply = dash::validation_reply(key, &write, 1);
                        } else {
                            let (key, reply) = dash::key_exchange_reply(rng, &write).unwrap();
                            self.key = Some(key);
                            self.reply = reply;
                        }
                        self.writes.push((security::CONTROL_POINT, write));
                        Answer::Done
                    }
                    Step::Write(uuid, write) => {
                        self.writes.push((uuid, write));
                        Answer::Done
                    }
                    Step::Subscribe(uuid) => {
                        assert!(self.secured, "subscribed before the key was accepted");
                        self.subscribed.push(uuid);
                        Answer::Done
                    }
                    Step::Ask(uuid, write) => {
                        let at = self.asked;
                        self.asked += 1;
                        value = if self.refuses == Some(at) {
                            vec![write[0], write[1], write[2], 2]
                        } else {
                            dash::assignment_result(&write).unwrap()
                        };
                        self.writes.push((uuid, write));
                        if self.ignores == Some(at) {
                            Answer::Failed
                        } else {
                            Answer::Value(&value)
                        }
                    }
                    Step::MakeKeys => {
                        self.made_keys = true;
                        Answer::Keys(KeyExchange::new(rng).unwrap())
                    }
                    Step::Save(key) => {
                        self.saved = Some(key);
                        Answer::Done
                    }
                    Step::Secured => {
                        self.secured = true;
                        Answer::Done
                    }
                    Step::Ready(ready) => return Ok(ready),
                };
                step = session.answer(rng, answer)?;
            }
        }
    }

    const READY: Ready = Ready {
        capability: 7,
        refused: 0,
        unanswered: 0,
    };

    #[test]
    fn an_empty_dash_is_paired_then_set_up() {
        let mut dash = Fake::default();
        assert_eq!(dash.serve(None, None), Ok(READY));
        assert!(dash.made_keys && dash.secured);
        assert!(dash.saved.is_some() && dash.saved == dash.key);
        assert_eq!(dash.subscribed, SUBSCRIPTIONS);
        let assignments: Vec<_> = dash
            .writes
            .iter()
            .filter(|(uuid, _)| *uuid == assign::CONTROL)
            .map(|(_, write)| write.clone())
            .collect();
        let mut expected = setup_writes(true);
        expected.push(assignment::END.to_vec());
        assert_eq!(assignments, expected);
    }

    #[test]
    fn a_key_pair_made_ahead_is_used() {
        let exchange = KeyExchange::new(&mut rand::rng()).unwrap();
        let request = exchange.request();
        let mut dash = Fake::default();
        assert_eq!(dash.serve(None, Some(exchange)), Ok(READY));
        assert!(!dash.made_keys);
        assert_eq!(dash.writes[0], (security::CONTROL_POINT, request));
    }

    #[test]
    fn a_dash_that_knows_us_is_not_paired_again() {
        let key = SessionKey([4; 16]);
        let mut dash = Fake::holding(&key);
        assert_eq!(dash.serve(Some(key), None), Ok(READY));
        assert!(!dash.made_keys && dash.saved.is_none());
    }

    #[test]
    fn a_dash_that_was_reset_is_paired_again() {
        let old = SessionKey([4; 16]);
        let mut dash = Fake::default();
        assert_eq!(dash.serve(Some(old.clone()), None), Ok(READY));
        assert!(dash.saved.is_some_and(|new| new != old));
    }

    #[test]
    fn another_devices_dash_is_left_alone() {
        let mut dash = Fake::holding(&SessionKey([4; 16]));
        assert_eq!(dash.serve(None, None), Err(Error::HeldByAnother));
        assert_eq!(dash.writes, []);
    }

    #[test]
    fn a_wrong_key_ends_before_setup() {
        let mut dash = Fake::holding(&SessionKey([4; 16]));
        let result = dash.serve(Some(SessionKey([5; 16])), None);
        assert!(matches!(result, Err(Error::Validation(_))), "{result:?}");
        assert!(!dash.secured && dash.subscribed.is_empty());
    }

    #[test]
    fn setup_survives_what_the_dash_will_not_answer() {
        let key = SessionKey([4; 16]);
        let mut dash = Fake {
            no_capability: true,
            refuses: Some(3),
            ignores: Some(5),
            ..Fake::holding(&key)
        };
        assert_eq!(
            dash.serve(Some(key), None),
            Ok(Ready {
                capability: capability::SCREEN,
                refused: 1,
                unanswered: 1,
            })
        );
        assert_eq!(dash.asked, setup_writes(true).len());
    }

    #[test]
    fn an_answer_that_does_not_fit_ends_the_session() {
        let rng = &mut rand::rng();
        let (mut session, _) = Session::new(None, None, false);
        assert_eq!(session.answer(rng, Answer::Done), Err(Error::OutOfOrder));
        assert_eq!(
            session.answer(rng, Answer::Value(&[0])),
            Err(Error::OutOfOrder)
        );
        let (mut session, _) = Session::new(None, None, false);
        assert_eq!(session.answer(rng, Answer::Failed), Err(Error::NoAnswer));
    }
}
