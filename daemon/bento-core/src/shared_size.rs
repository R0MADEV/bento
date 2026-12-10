//! A terminal has one size, shared by every client showing it: the last one
//! a client asked for. The client that types is the one in use, so it gets
//! its size back.

/// The size a client takes back as it types: the one it asked for, when the
/// terminal is now at another (someone else resized it). Typing makes it the
/// client in use, so the shell is drawn for it again — every client alike.
pub fn size_to_claim(own: Option<(u16, u16)>, current: Option<(u16, u16)>) -> Option<(u16, u16)> {
    let own = own?;
    let is_other_size = current != Some(own);
    is_other_size.then_some(own)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_takes_back_the_size_someone_else_changed() {
        assert_eq!(size_to_claim(Some((40, 120)), Some((30, 80))), Some((40, 120)));
        assert_eq!(size_to_claim(Some((40, 120)), Some((40, 120))), None, "already its own");
        assert_eq!(size_to_claim(None, Some((30, 80))), None, "it never said its size");
    }
}
