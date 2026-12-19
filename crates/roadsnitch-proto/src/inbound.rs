//! Messages the TFT sends: button presses and command receipts.

use crate::Error;

/// A handlebar function, as assigned on AssignmentControl and reported on
/// FunctionNotificationSource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Function {
    Previous = 1,
    Next = 2,
    Back = 3,
    Select = 4,
    VolumeUp = 5,
    VolumeDown = 6,
    VolumeMute = 7,
    Menu = 8,
    /// The rider switched the dash to the app's screens.
    ModeApp = 9,
    /// The rider switched the dash back to its own screens.
    ModeDash = 10,
}

impl TryFrom<u8> for Function {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        use Function::*;
        Ok(match value {
            1 => Previous,
            2 => Next,
            3 => Back,
            4 => Select,
            5 => VolumeUp,
            6 => VolumeDown,
            7 => VolumeMute,
            8 => Menu,
            9 => ModeApp,
            10 => ModeDash,
            _ => {
                return Err(Error::Unknown {
                    field: "function",
                    value,
                });
            }
        })
    }
}

/// Decode a FunctionNotificationSource notification.
pub fn button(notification: &[u8]) -> Result<Function, Error> {
    let first = notification.first().ok_or(Error::Length {
        expected: 1,
        actual: 0,
    })?;
    Function::try_from(*first)
}

/// The TFT's acknowledgement of a screen command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receipt {
    pub command: u8,
    pub request_id: u8,
    pub status: u8,
    pub error_position: Option<u8>,
}

/// Decode a receipt: `command ‖ request-id ‖ status [‖ error-position]`.
pub fn receipt(data: &[u8]) -> Result<Receipt, Error> {
    match *data {
        [command, request_id, status] => Ok(Receipt {
            command,
            request_id,
            status,
            error_position: None,
        }),
        [command, request_id, status, position] => Ok(Receipt {
            command,
            request_id,
            status,
            error_position: Some(position),
        }),
        _ => Err(Error::Length {
            expected: 3,
            actual: data.len(),
        }),
    }
}

/// The TFT's answer to one AssignmentControl write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssignmentResult {
    pub command: u8,
    pub request_id: u16,
    pub status: u8,
    pub error_position: Option<u8>,
}

impl AssignmentResult {
    /// These statuses count as success; anything else fails setup.
    pub fn ok(&self) -> bool {
        matches!(self.status, 1 | 13)
    }
}

/// Decode an AssignmentControl notification:
/// `command ‖ request-id(u16 LE) ‖ status [‖ error-position]`.
pub fn assignment_result(data: &[u8]) -> Result<AssignmentResult, Error> {
    let (head, error_position) = match *data {
        [a, b, c, d] => ([a, b, c, d], None),
        [a, b, c, d, e] => ([a, b, c, d], Some(e)),
        _ => {
            return Err(Error::Length {
                expected: 4,
                actual: data.len(),
            });
        }
    };
    Ok(AssignmentResult {
        command: head[0],
        request_id: u16::from_le_bytes([head[1], head[2]]),
        status: head[3],
        error_position,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignment_results() {
        let r = assignment_result(&[0x01, 0x02, 0x01, 0x01]).unwrap();
        assert_eq!(r.request_id, 0x0102);
        assert!(r.ok());
        assert!(assignment_result(&[0x01, 0x02, 0x00, 13]).unwrap().ok());
        let bad = assignment_result(&[0x01, 0x02, 0x00, 0x04, 0x03]).unwrap();
        assert!(!bad.ok());
        assert_eq!(bad.error_position, Some(3));
        assert!(assignment_result(&[0x01, 0x02, 0x00]).is_err());
    }

    #[test]
    fn decodes_every_function() {
        for v in 1..=10u8 {
            assert_eq!(Function::try_from(v).unwrap() as u8, v);
        }
        assert!(Function::try_from(0).is_err());
        assert!(Function::try_from(11).is_err());
    }

    #[test]
    fn button_reads_first_byte() {
        assert_eq!(button(&[0x02]), Ok(Function::Next));
        assert!(button(&[]).is_err());
    }

    #[test]
    fn receipts() {
        assert_eq!(receipt(&[0x01, 0x07, 0x00]).unwrap().error_position, None);
        assert_eq!(
            receipt(&[0x01, 0x07, 0x02, 0x05]).unwrap(),
            Receipt {
                command: 1,
                request_id: 7,
                status: 2,
                error_position: Some(5)
            }
        );
        assert!(receipt(&[0x01, 0x07]).is_err());
        assert!(receipt(&[0; 5]).is_err());
    }
}
