//! A password or a pairing code on its way from the page to the system. It can't be printed
//! by accident, and it is wiped from memory when it is let go.

use std::fmt;

#[derive(Clone, Default, PartialEq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: String) -> Secret {
        Secret(s)
    }

    /// The words themselves: only for handing them to the system.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut std::mem::take(&mut self.0).into_bytes());
    }
}

/// Overwrite it in a way the compiler does not leave out.
pub fn wipe<T: Copy + Default>(v: &mut [T]) {
    for x in v {
        unsafe { std::ptr::write_volatile(x, T::default()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_never_printed() {
        let s = Secret::new("hunter22 ü".into());
        assert_eq!(s.reveal(), "hunter22 ü");
        assert!(!format!("{s:?} {:?}", Some(s.clone())).contains("hunter"));
        let mut v = *b"abc";
        wipe(&mut v);
        assert_eq!(v, [0; 3]);
    }
}
