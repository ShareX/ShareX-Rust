//! ICMP echo packets (RFC 792), for the systems where ShareX sends them itself.

/// The bytes sent after the header: 32, like .NET's `Ping`.
const PAYLOAD: &[u8; 32] = b"abcdefghijklmnopqrstuvwabcdefghi";

/// An echo request with `identifier` and `sequence`.
pub fn echo_request(identifier: u16, sequence: u16) -> Vec<u8> {
    let mut packet = vec![8, 0, 0, 0];
    packet.extend_from_slice(&identifier.to_be_bytes());
    packet.extend_from_slice(&sequence.to_be_bytes());
    packet.extend_from_slice(PAYLOAD);
    let sum = checksum(&packet);
    packet[2..4].copy_from_slice(&sum.to_be_bytes());
    packet
}

/// Whether `datagram` is the echo reply to the request with `sequence`. macOS hands datagram ICMP sockets the IPv4
/// header too, Linux only the ICMP message; an ICMP message starts with its type (0 for a reply), never with the 4
/// of an IPv4 header. Linux sets the identifier itself, so only the sequence and the payload are compared.
pub fn is_echo_reply(datagram: &[u8], sequence: u16) -> bool {
    let message = match datagram.first() {
        Some(b) if b >> 4 == 4 => datagram.get(usize::from(b & 0x0F) * 4..).unwrap_or_default(),
        _ => datagram,
    };
    message.len() >= 8 + PAYLOAD.len() && message[0] == 0 && message[6..8] == sequence.to_be_bytes() && message[8..8 + PAYLOAD.len()] == PAYLOAD[..]
}

/// The Internet checksum: the ones' complement of the ones' complement sum of the 16-bit words.
fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = data.chunks(2).map(|c| u32::from(u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]))).sum();
    while sum > 0xFFFF {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_a_request_with_a_valid_checksum() {
        let packet = echo_request(0x1234, 7);
        assert_eq!(&packet[..2], &[8, 0]);
        assert_eq!(&packet[4..8], &[0x12, 0x34, 0, 7]);
        assert_eq!(packet.len(), 40);
        // A packet with its checksum in place sums to zero.
        assert_eq!(checksum(&packet), 0);
        // RFC 1071's example: the words sum to 0xDDF2.
        assert_eq!(checksum(&[0x00, 0x01, 0xF2, 0x03, 0xF4, 0xF5, 0xF6, 0xF7]), !0xDDF2);
    }

    #[test]
    fn matches_replies_with_and_without_the_ip_header() {
        let mut reply = echo_request(1, 9);
        reply[0] = 0;
        assert!(is_echo_reply(&reply, 9));
        assert!(!is_echo_reply(&reply, 10));
        let mut with_header = vec![0x45];
        with_header.extend_from_slice(&[0; 19]);
        with_header.extend_from_slice(&reply);
        assert!(is_echo_reply(&with_header, 9));
        // The request itself (type 8), as seen on loopback.
        assert!(!is_echo_reply(&echo_request(1, 9), 9));
        assert!(!is_echo_reply(&[0x45, 0, 0], 9));
        assert!(!is_echo_reply(&[], 9));
    }
}
