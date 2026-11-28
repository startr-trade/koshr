//! koshr-verify: checks that a git commit or tag is signed, over exactly the bytes git signed,
//! by a key that Sigillr binds to a live identity, and that the identity may sign the target ref.
//!
//! The library never runs git or any other program and never touches the network itself:
//! callers hand it raw object bytes, and identities come through a [`Resolver`].

pub mod object;
pub mod openpgp;
pub mod policy;
pub mod resolver;
#[cfg(feature = "sigillr")]
pub mod sigillr;
pub mod sshsig;
#[cfg(feature = "testing")]
pub mod testing;
pub mod verdict;
pub mod verifier;

pub use object::{ObjectKind, ParseError, RawSignature, SignedObject, split};
pub use policy::{Policy, PolicyError};
pub use resolver::{ResolveError, Resolved, Resolver};
#[cfg(feature = "sigillr")]
pub use sigillr::SigillrResolver;
pub use verdict::{Accepted, Reason, Refusal, Verdict};
pub use verifier::Verifier;
