// THE HARNESS OF THE AUDIT: it compiles the port of the original ALONE
// (the contract, the traits and the bodies) and calls every body with an
// EMPTY request (the request of the capture of the oracle corpus).
//
// WHY IT EXISTS: the whole crate of the daemon does not compile in a
// machine with 5 GB of RAM (rustc is killed by the OOM killer) and the
// port only needs the contract, the traits and `crate::sys`.
//
// THE SOURCES OF THE PORT are SYMLINKS: the harness reads the files that
// the port has, it does not copy them.

pub mod antigravity_rpc {
    pub mod contract {
        include!("../../../../../../artifacts/re/contract/contract_rpc_generated.rs");
    }
    pub mod port {
        include!("../../../../../../artifacts/re/port/port_generated.rs");
    }
    pub use contract::*;
    pub use port::*;
}

pub mod sys {
    pub fn uid_actual() -> String {
        "0".to_string()
    }
}

pub mod antigravity_port;
