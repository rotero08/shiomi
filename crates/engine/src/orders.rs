//! From what comes over a socket to orders: one line of JSON for each message.
use shiocore::Order;

use crate::say;

/// Takes the whole lines out of what was read. Messages that we do not know are left out: they come from a newer
/// program.
pub fn lines(half: &mut Vec<u8>) -> Vec<Order> {
    let Some(end) = half.iter().rposition(|byte| *byte == b'\n') else { return Vec::new() };
    let rest = half.split_off(end + 1);
    let whole = std::mem::replace(half, rest);
    let mut orders = Vec::new();
    for line in whole.split(|byte| *byte == b'\n').filter(|line| !line.is_empty()) {
        match serde_json::from_slice(line) {
            Ok(order) => orders.push(order),
            Err(e) => say!("a message that nobody knows: {e}"),
        }
    }
    orders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_messages_wait_for_their_end() {
        let mut half = b"\"close\"\nnonsense\n\"sto".to_vec();
        assert_eq!(lines(&mut half), [Order::Close]);
        half.extend(b"p\"\n");
        assert_eq!(lines(&mut half), [Order::Stop]);
        assert!(half.is_empty());
    }
}
