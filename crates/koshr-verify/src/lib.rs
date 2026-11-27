//! koshr-verify: checks that a git commit or tag is signed, over exactly the bytes git signed,
//! by a key that Sigillr binds to a live identity, and that the identity may sign the target ref.
//!
//! The library never runs git or any other program and never touches the network itself:
//! callers hand it raw object bytes, and identities come through a resolver.

pub mod object;

pub use object::{ObjectKind, ParseError, RawSignature, SignedObject, split};
