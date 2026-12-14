//! Qualified transport is separate from preview and diagnostics. There is no
//! approved motion source or release enrollment. Compile the sender behind an
//! off-by-default flag, without a CLI, runtime hook, key lookup or live pipe.
#![allow(dead_code)]

#[path = "elbow_pose/client.rs"]
mod client;
#[path = "elbow_diagnostic/windows.rs"]
mod windows;
#[path = "elbow_pose/wire.rs"]
mod wire;

// Deliberately uninhabited. A reviewed deployment needs distinct enrollment
// and per-lease verified hardware AND independent raw-space evidence, not just
// a signed image, syntactically valid sample, or valid diagnostic signature.
// Wire geometry is already in a proved writer-world mapping. The HMD optical
// raw-space relationship alone does not establish a virtual driver's raw frame.
enum Policy {}
impl Policy {
    fn approved() -> Option<Self> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn feature_does_not_enroll_a_source_or_key() {
        assert!(super::Policy::approved().is_none());
    }
}
