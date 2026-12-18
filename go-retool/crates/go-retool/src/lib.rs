//! Conservative Go pclntab reader. It parses the modern Go 1.18+ functab
//! representation (two u32 fields per record) and intentionally does not
//! pretend to recover moduledata or absolute VAs without an explicit mapping.
#![forbid(unsafe_code)]

pub mod address;
pub mod anchors;
pub mod callgraph;
pub mod container;
pub mod contract;
pub mod corespec;
pub mod dataflow;
pub mod descriptor;
pub mod embed;
pub mod error;
pub mod filetab;
pub mod handlers;
pub mod inflate;
pub mod llm;
pub mod llmspec;
// The spec of a script that has to become native (the input of the parasite
// of the nativization).
pub mod nativespec;
pub mod model;
pub mod moduledata;
pub mod module_chain;
pub mod pctab;
pub mod plan;
pub mod protodesc;
pub mod queue;
pub mod pclntab;
pub mod reader;
pub mod sha256;
pub mod stackmap;
pub mod symbols;
pub mod wire;

pub use error::{Error, Result};
pub use pclntab::{parse_go118_plus, ParseOptions};
pub use symbols::{build_export, parse_json, parse_tsv, to_rizin_script, to_tsv, SymbolExport};
pub use anchors::{Anchor, AnchorExport};
