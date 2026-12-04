//! Optional firmware check for the original V9 PRO receiver (issue #1).
//! Wire format and cutoff are documented by the independent MyFinder M HUB investigation.

use super::transport::{Clock, Link};

const REPORT_ID: u8 = 0xAA;
const REPORT_LEN: usize = 64;
const MIN_BATTERY_VERSION: u16 = 8;

fn request() -> [u8; REPORT_LEN] {
    let mut bytes = [0; REPORT_LEN];
    bytes[..3].copy_from_slice(&[REPORT_ID, 1, 1]);
    bytes
}

fn parse_version(reply: &[u8]) -> Option<u16> {
    if reply.len() != REPORT_LEN || !reply.starts_with(&[REPORT_ID, 1]) || reply == request() {
        return None;
    }
    let digits = &reply[2..6];
    // A blank reply or nondecimal fields do not prove an unsupported firmware.
    if digits.iter().all(|&d| d == 0) || digits.iter().any(|&d| d > 9) {
        return None;
    }
    Some(
        digits
            .iter()
            .fold(0, |version, &d| version * 10 + u16::from(d)),
    )
}

/// Recognize only a feature-only descriptor whose sole report is AA, 64 bytes
/// including the ID. Unsupported HID item formats fail closed.
pub fn has_version_report(mut descriptor: &[u8]) -> bool {
    let mut size = 0_u32;
    let mut count = 0_u32;
    let mut id = 0;
    let mut bits = 0_u32;
    while let Some((&prefix, rest)) = descriptor.split_first() {
        if prefix == 0xFE {
            return false;
        }
        let len = [0, 1, 2, 4][usize::from(prefix & 3)];
        let Some((value, rest)) = rest.split_at_checked(len) else {
            return false;
        };
        descriptor = rest;
        let mut data = [0; 4];
        data[..len].copy_from_slice(value);
        let value = u32::from_le_bytes(data);
        match prefix & 0xFC {
            0x74 => size = value,
            0x94 => count = value,
            0x84 => id = value,
            // Input, Output and global Push/Pop are not part of this narrow interface.
            0x80 | 0x90 | 0xA4 | 0xB4 => return false,
            0xB0 => {
                if id != u32::from(REPORT_ID) || size == 0 || count == 0 {
                    return false;
                }
                let Some(total) = size.checked_mul(count).and_then(|n| bits.checked_add(n)) else {
                    return false;
                };
                bits = total;
            }
            _ => {}
        }
    }
    bits == (REPORT_LEN as u32 - 1) * 8
}

pub fn unsupported_version(link: &mut dyn Link, clock: &dyn Clock) -> Option<u16> {
    link.send_feature(&request()).ok()?;
    clock.sleep_ms(300);
    let mut bytes = [0; REPORT_LEN];
    bytes[0] = REPORT_ID;
    let len = link.get_feature(&mut bytes).ok()?;
    let version = parse_version(bytes.get(..len)?)?;
    (version < MIN_BATTERY_VERSION).then_some(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::transport::mock::{FakeClock, MockLink};
    use std::sync::atomic::Ordering;

    fn reply(version: [u8; 4]) -> Vec<u8> {
        let mut bytes = vec![0; REPORT_LEN];
        bytes[..2].copy_from_slice(&[REPORT_ID, 1]);
        bytes[2..6].copy_from_slice(&version);
        bytes
    }

    #[test]
    fn receiver_0003_is_distinguished_from_supported_firmware() {
        let clock = FakeClock::default();
        let mut old = MockLink::with_feature_replies(vec![Ok(reply([0, 0, 0, 3]))]);
        assert_eq!(unsupported_version(&mut old, &clock), Some(3));
        assert_eq!(old.sent_features, [request().to_vec()]);
        assert!(old.sent_outputs.is_empty());
        assert_eq!(clock.slept_ms.load(Ordering::Relaxed), 300);

        for version in [[0, 0, 0, 8], [0, 0, 2, 1]] {
            let mut link = MockLink::with_feature_replies(vec![Ok(reply(version))]);
            assert_eq!(unsupported_version(&mut link, &clock), None);
        }
    }

    #[test]
    fn unknown_version_does_not_block_normal_query() {
        let clock = FakeClock::default();
        for response in [
            Err("not supported".into()),
            Ok(vec![REPORT_ID, 1, 0, 0, 0, 3]),
            Ok(request().to_vec()),
            Ok(reply([0, 0, 0, 0])),
            Ok(reply([0, 0, 0, 0xFF])),
        ] {
            let mut link = MockLink::with_feature_replies(vec![response]);
            assert_eq!(unsupported_version(&mut link, &clock), None);
        }
    }

    #[test]
    fn firmware_query_requires_the_exact_feature_report() {
        let descriptor = [0x85, 0xAA, 0x75, 8, 0x95, 63, 0xB1, 2];
        assert!(has_version_report(&descriptor));
        let mut different_id = descriptor;
        different_id[1] = 0xAB;
        assert!(!has_version_report(&different_id));
        let mut short = descriptor;
        short[5] = 62;
        assert!(!has_version_report(&short));
        assert!(!has_version_report(&descriptor[..7]));
        let mut additional_output = descriptor.to_vec();
        additional_output.extend([0x91, 2]);
        assert!(!has_version_report(&additional_output));
    }
}
