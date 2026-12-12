//! `re_record` — the two schemas of the distribution package as typed Rust
//! structures, with validation, and the finding that carries its verification
//! record.
//!
//! WHAT
//! ---
//! The package `lto-decomp/schemas/` holds two JSON schemas: the scratchpad entry
//! (`scratchpad-entry-v3.json`) and the verification record
//! (`verification-record-v3.json`).  A schema that nothing reads is a
//! document; here they are Rust types with validation, so a record that does
//! not obey them cannot be built.
//!
//! WHAT IS BETTER, MEASURED
//! -------------------------
//! * The enumerations are validated by the deserializer itself: an unknown
//!   architecture, an unknown ABI or an unknown verdict is an error of the
//!   parse, not a string that slips through.
//! * The patterns of the schemas (`^0x[0-9a-f]{1,16}$`, `^[0-9a-f]{64}$`) are checked
//!   by the validation, with the field that failed in the message.
//! * `additionalProperties: false` is `deny_unknown_fields`: a field that the
//!   schema does not declare is rejected by the parse.
//! * Every finding of a reverse engineering session carries a verification
//!   record, and the seal of the finding checks the Absolute Set Closure
//!   Lemma (section 15.2) at RUNTIME: a claim that is absolute needs a
//!   guarantee class of the absolute set, whatever the record says.
//! * The obligations of the section 15.1 are dischargeable: the engine says
//!   what is missing to discharge each one (section 15.3).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The architectures of the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Arch {
    #[serde(rename = "aarch64")]
    Aarch64,
    #[serde(rename = "aarch32")]
    Aarch32,
    #[serde(rename = "x86_64")]
    X86_64,
    #[serde(rename = "x86_32")]
    X86_32,
    #[serde(rename = "x86_16")]
    X86_16,
    #[serde(rename = "riscv32")]
    Riscv32,
    #[serde(rename = "riscv64")]
    Riscv64,
    #[serde(rename = "mips32")]
    Mips32,
    #[serde(rename = "mips64")]
    Mips64,
    #[serde(rename = "ppc32")]
    Ppc32,
    #[serde(rename = "ppc64")]
    Ppc64,
    #[serde(rename = "wasm32")]
    Wasm32,
    #[serde(rename = "wasm64")]
    Wasm64,
    #[serde(rename = "other")]
    Other,
}

/// The application binary interfaces of the package (the 25 of the section 9.2
/// plus the two extension values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Abi {
    #[serde(rename = "aapcs64")]
    Aapcs64,
    #[serde(rename = "aapcs64_apple")]
    Aapcs64Apple,
    #[serde(rename = "aapcs64_windows")]
    Aapcs64Windows,
    #[serde(rename = "aapcs32")]
    Aapcs32,
    #[serde(rename = "aapcs32_vfp")]
    Aapcs32Vfp,
    #[serde(rename = "sysv_amd64")]
    SysvAmd64,
    #[serde(rename = "win64")]
    Win64,
    #[serde(rename = "i386_cdecl")]
    I386Cdecl,
    #[serde(rename = "i386_stdcall")]
    I386Stdcall,
    #[serde(rename = "i386_fastcall")]
    I386Fastcall,
    #[serde(rename = "i386_thiscall_msvc")]
    I386ThiscallMsvc,
    #[serde(rename = "dos_near")]
    DosNear,
    #[serde(rename = "dos_far")]
    DosFar,
    #[serde(rename = "riscv_ilp32")]
    RiscvIlp32,
    #[serde(rename = "riscv_ilp32d")]
    RiscvIlp32d,
    #[serde(rename = "riscv_lp64")]
    RiscvLp64,
    #[serde(rename = "riscv_lp64d")]
    RiscvLp64d,
    #[serde(rename = "mips_o32")]
    MipsO32,
    #[serde(rename = "mips_n32")]
    MipsN32,
    #[serde(rename = "mips_n64")]
    MipsN64,
    #[serde(rename = "ppc32_sysv")]
    Ppc32Sysv,
    #[serde(rename = "ppc64_elfv1")]
    Ppc64Elfv1,
    #[serde(rename = "ppc64_elfv2")]
    Ppc64Elfv2,
    #[serde(rename = "wasm_basic_c_abi")]
    WasmBasicCAbi,
    #[serde(rename = "internal_lto")]
    InternalLto,
    #[serde(rename = "unknown")]
    Unknown,
}

/// The guarantee classes of the package.
///
/// The scratchpad and the record do NOT declare the same enumeration: the
/// scratchpad has `formal_data_flow_relative` and the record does not, while the
/// section 9.2 of the specification says that they are identical.  The
/// divergence is kept here (the type knows the nine values) and the record
/// rejects the relative one in its validation, with the evidence of the
/// section that says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GuaranteeClass {
    #[serde(rename = "formal_control_flow")]
    FormalControlFlow,
    #[serde(rename = "formal_data_flow_absolute")]
    FormalDataFlowAbsolute,
    #[serde(rename = "formal_data_flow_relative")]
    FormalDataFlowRelative,
    #[serde(rename = "formal_trace_equivalence")]
    FormalTraceEquivalence,
    #[serde(rename = "execution_empirical")]
    ExecutionEmpirical,
    #[serde(rename = "byte_exact")]
    ByteExact,
    #[serde(rename = "rehabilitated_partial")]
    RehabilitatedPartial,
    #[serde(rename = "structural_hypothesis")]
    StructuralHypothesis,
    #[serde(rename = "none")]
    None,
}

impl GuaranteeClass {
    /// The name of the class, as the schemas write it.
    pub fn as_str(self) -> &'static str {
        match self {
            GuaranteeClass::FormalControlFlow => "formal_control_flow",
            GuaranteeClass::FormalDataFlowAbsolute => "formal_data_flow_absolute",
            GuaranteeClass::FormalDataFlowRelative => "formal_data_flow_relative",
            GuaranteeClass::FormalTraceEquivalence => "formal_trace_equivalence",
            GuaranteeClass::ExecutionEmpirical => "execution_empirical",
            GuaranteeClass::ByteExact => "byte_exact",
            GuaranteeClass::RehabilitatedPartial => "rehabilitated_partial",
            GuaranteeClass::StructuralHypothesis => "structural_hypothesis",
            GuaranteeClass::None => "none",
        }
    }

    /// Whether the class is in the absolute set of the closure lemma.
    pub fn is_absolute(self) -> bool {
        matches!(
            self,
            GuaranteeClass::FormalControlFlow | GuaranteeClass::FormalTraceEquivalence
        )
    }
}

/// The status of a contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Status {
    #[serde(rename = "verified")]
    Verified,
    #[serde(rename = "partial")]
    Partial,
    #[serde(rename = "hypothesis")]
    Hypothesis,
    #[serde(rename = "abandoned")]
    Abandoned,
}

/// The track of a verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Track {
    #[serde(rename = "A")]
    A,
    #[serde(rename = "A_prime")]
    APrime,
    #[serde(rename = "B")]
    B,
}

/// The layer of the cascade that produced a verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Layer {
    #[serde(rename = "cf-gkat")]
    CfGkat,
    #[serde(rename = "faultless")]
    Faultless,
    #[serde(rename = "pcode-trans")]
    PcodeTrans,
    #[serde(rename = "chisel")]
    Chisel,
    #[serde(rename = "echo")]
    Echo,
    #[serde(rename = "basil")]
    Basil,
    #[serde(rename = "decir")]
    Decir,
    #[serde(rename = "cluster")]
    Cluster,
}

/// The verdict of a verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Verdict {
    #[serde(rename = "proved")]
    Proved,
    #[serde(rename = "disproved")]
    Disproved,
    #[serde(rename = "unknown")]
    Unknown,
    #[serde(rename = "out_of_envelope")]
    OutOfEnvelope,
    #[serde(rename = "hypothesis")]
    Hypothesis,
}

/// The logics of a solver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SmtLogic {
    #[serde(rename = "QF_ABV")]
    QfAbv,
    #[serde(rename = "QF_ABVFP")]
    QfAbvfp,
    #[serde(rename = "QF_AUFBV")]
    QfAufbv,
    #[serde(rename = "QF_AUFBVFP")]
    QfAufbvfp,
    #[serde(rename = "algebraic")]
    Algebraic,
    #[serde(rename = "none")]
    None,
}

impl Default for AbandonmentReason {
    fn default() -> Self {
        AbandonmentReason::None
    }
}

/// The reason of an abandonment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AbandonmentReason {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "timeout")]
    Timeout,
    #[serde(rename = "memory")]
    Memory,
    #[serde(rename = "conflicts")]
    Conflicts,
    #[serde(rename = "unknown_result")]
    UnknownResult,
    #[serde(rename = "instruction_wall")]
    InstructionWall,
    #[serde(rename = "microop_wall")]
    MicroopWall,
    #[serde(rename = "loop_wall")]
    LoopWall,
    #[serde(rename = "block_wall")]
    BlockWall,
    #[serde(rename = "unsupported_instruction")]
    UnsupportedInstruction,
    #[serde(rename = "unsupported_relocation")]
    UnsupportedRelocation,
    #[serde(rename = "unsupported_architecture")]
    UnsupportedArchitecture,
    #[serde(rename = "no_semantics_backend")]
    NoSemanticsBackend,
    #[serde(rename = "config_budget")]
    ConfigBudget,
}

/// The contract of a function (the `contract` of the scratchpad).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    /// The ABI that governs the function.
    pub abi: Abi,
    /// The conditions that the caller must hold.
    pub pre: Vec<String>,
    /// The conditions that the function establishes.
    pub post: Vec<String>,
    /// The effects that the function has outside of its result.
    pub side_effects: Vec<String>,
    /// Whether the function takes a variable number of arguments.
    pub variadic: bool,
}

/// The entry of the scratchpad (the schema `scratchpad-entry-v3.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScratchpadEntry {
    /// The name of the function.
    pub function: String,
    /// The architecture of the function.
    pub arch: Arch,
    /// The address of the function, in hexadecimal.
    pub address: String,
    /// The digest of the body of the function in CIRX.
    pub cirx_sha256: String,
    /// The contract of the function.
    pub contract: Contract,
    /// The status of the contract.
    pub status: Status,
    /// The guarantee class of the strongest positive verdict.
    pub guarantee_class: GuaranteeClass,
    /// The relocations that the lifter does not support.
    pub unsupported_relocations: Vec<String>,
}

/// The solver of a verification.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solver {
    /// The name of the solver.
    pub name: String,
    /// The version of the solver.
    pub version: String,
}

/// The resources that a verification used.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceUsed {
    /// The milliseconds of wall clock.
    pub time_ms: u64,
    /// The megabytes of memory.
    pub memory_mb: u64,
    /// The queries that the solver answered.
    pub solver_queries: u64,
}

/// The record of a verification (the schema `verification-record-v3.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerificationRecord {
    /// The track of the verification.
    pub track: Track,
    /// The architecture of the function.
    pub arch: Arch,
    /// The layer that produced the verdict.
    pub layer: Layer,
    /// The name of the function.
    pub function: String,
    /// The verdict.
    pub verdict: Verdict,
    /// The guarantee class of the verdict.
    pub guarantee_class: GuaranteeClass,
    /// The logics that the solver used.
    pub smt_logics: Vec<SmtLogic>,
    /// The solver, when there was one.
    #[serde(default)]
    pub solver: Option<Solver>,
    /// The assumptions of the verification.
    #[serde(default)]
    pub assumptions: Vec<String>,
    /// The reason of the abandonment, when there was one.
    #[serde(default)]
    pub abandonment_reason: AbandonmentReason,
    /// The resources that the verification used.
    pub resource_used: ResourceUsed,
    /// The counterexample, when the verdict was negative.
    #[serde(default)]
    pub counterexample: Option<serde_json::Value>,
    /// The digest of the body of the function in CIRX.
    pub cirx_sha256: String,
}

/// Whether a text is the hexadecimal address that the schema demands.
pub fn is_address(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("0x") else {
        return false;
    };
    !rest.is_empty()
        && rest.len() <= 16
        && rest
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

/// Whether a text is the digest that the schema demands.
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

impl ScratchpadEntry {
    /// The errors of the entry: the empty list when it obeys the schema.
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.function.is_empty() {
            errors.push(
                "the field function is empty and the schema demands one character at least"
                    .to_string(),
            );
        }
        if !is_address(&self.address) {
            errors.push(format!(
                "the field address ({}) does not obey the pattern of the schema",
                self.address
            ));
        }
        if !is_sha256(&self.cirx_sha256) {
            errors.push(format!(
                "the field cirx_sha256 ({}) does not obey the pattern of the schema",
                self.cirx_sha256
            ));
        }
        errors
    }
}

impl VerificationRecord {
    /// The errors of the record: the empty list when it obeys the schema.
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.function.is_empty() {
            errors.push(
                "the field function is empty and the schema demands one character at least"
                    .to_string(),
            );
        }
        if !is_sha256(&self.cirx_sha256) {
            errors.push(format!(
                "the field cirx_sha256 ({}) does not obey the pattern of the schema",
                self.cirx_sha256
            ));
        }
        // The enumeration of the guarantee class of the record is the one of
        // the section 3.7: the relative class is not in it.
        if self.guarantee_class == GuaranteeClass::FormalDataFlowRelative {
            errors.push(
                "the guarantee class formal_data_flow_relative is not in the enumeration of the record"
                    .to_string(),
            );
        }
        // The logics are a set.
        let mut seen: BTreeSet<SmtLogic> = BTreeSet::new();
        for logic in &self.smt_logics {
            if !seen.insert(*logic) {
                errors.push(format!(
                    "the logic {:?} is repeated and the set does not allow it",
                    logic
                ));
            }
        }
        // Rule 1 of the soundness rules: a proved record needs a logic that is
        // not "none".
        if self.verdict == Verdict::Proved {
            if self.smt_logics.is_empty() {
                errors.push("the verdict is proved with no logic".to_string());
            }
            if self.smt_logics.contains(&SmtLogic::None) {
                errors.push("the verdict is proved with the logic none".to_string());
            }
        }
        errors
    }
}

// ========================================================================= //
// THE FINDING THAT CARRIES ITS VERIFICATION RECORD
// ========================================================================= //

/// A finding of a reverse engineering session.
///
/// It always carries its verification record: the type cannot be built
/// without one, and the seal of the finding checks the soundness rules of the
/// section 10.2 and the Absolute Set Closure Lemma of the section 15.2 at
/// RUNTIME.
#[derive(Debug, Clone, Serialize)]
pub struct ReFinding {
    /// The identifier of the finding.
    pub id: String,
    /// The title of the finding.
    pub title: String,
    /// The function that the finding is about.
    pub function: String,
    /// The architecture of the function.
    pub arch: Arch,
    /// The address of the function.
    pub address: String,
    /// The claim that the finding makes.
    pub claim: String,
    /// The guarantee class that the claim asserts.
    pub claim_class: GuaranteeClass,
    /// The confidence of the claim, between 0 and 1.
    pub confidence: f64,
    /// The record of the verification that backs the claim.
    pub record: VerificationRecord,
}

impl ReFinding {
    /// The errors that forbid the finding from being published.
    ///
    /// The absolute set is the one of the closure lemma of the section 15.2,
    /// which the caller takes from the model of the specification.
    pub fn seal(&self, absolute_set: &[String]) -> Vec<String> {
        let mut errors = self.record.validate();
        if self.function != self.record.function {
            errors.push(format!(
                "the finding is about {} and the record is about {}",
                self.function, self.record.function
            ));
        }
        if self.arch != self.record.arch {
            errors.push(format!(
                "the finding is for the architecture {:?} and the record is for {:?}",
                self.arch, self.record.arch
            ));
        }
        if !is_address(&self.address) {
            errors.push(format!(
                "the address of the finding ({}) does not obey the pattern of the schema",
                self.address
            ));
        }
        if !(0.0..=1.0).contains(&self.confidence) {
            errors.push(format!(
                "the confidence of the finding ({}) is not between 0 and 1",
                self.confidence
            ));
        }
        // Rule 1 of the soundness rules: a proved record needs a guarantee
        // class of the absolute set.
        if self.record.verdict == Verdict::Proved
            && !absolute_set.is_empty()
            && !absolute_set
                .iter()
                .any(|c| c == self.record.guarantee_class.as_str())
        {
            errors.push(format!(
                "the verdict is proved with the guarantee class {}, which is not in the absolute set ({})",
                self.record.guarantee_class.as_str(),
                absolute_set.join(", ")
            ));
        }
        // The lemma of the closure: a claim that is absolute needs a record
        // whose guarantee class is in the absolute set.
        if self.claim_class.is_absolute()
            && !absolute_set.is_empty()
            && !absolute_set
                .iter()
                .any(|c| c == self.record.guarantee_class.as_str())
        {
            errors.push(format!(
                "the claim asserts the absolute guarantee class {} and the record has {}, which is not in the absolute set",
                self.claim_class.as_str(),
                self.record.guarantee_class.as_str()
            ));
        }
        errors
    }

    /// Whether the finding can be published.
    pub fn is_sealed(&self, absolute_set: &[String]) -> bool {
        self.seal(absolute_set).is_empty()
    }
}

// ========================================================================= //
// THE DISCHARGE OF THE OBLIGATIONS
// ========================================================================= //

/// The state of the discharge of an obligation.
#[derive(Debug, Clone, Serialize)]
pub struct Discharge {
    /// The identifier of the obligation.
    pub id: String,
    /// The priority of the obligation.
    pub priority: String,
    /// The title of the obligation.
    pub title: String,
    /// Whether the obligation is discharged.
    pub discharged: bool,
    /// What is missing to discharge it.
    pub missing: Vec<String>,
}

/// The discharge of the obligations of the section 15.1, with the rule of the
/// section 15.3: the acceptance criteria, the content-addressed evidence, a
/// row of the ledger and a linter without issues.
pub fn discharge_obligations(
    model: &crate::re_spec::SpecModel,
    evidence: &BTreeMap<String, String>,
    ledger_verified: usize,
    linter_issues: usize,
) -> Vec<Discharge> {
    let mut out = Vec::new();
    for obligation in &model.obligations {
        let mut missing = Vec::new();
        let digest = evidence.get(&obligation.id);
        match digest {
            None => missing.push(
                "the acceptance criteria are not met: there is no evidence for this obligation"
                    .to_string(),
            ),
            Some(value) => {
                if !is_sha256(value) {
                    missing.push(
                        "the evidence is not archived under a content-addressed hash".to_string(),
                    );
                }
            }
        }
        if ledger_verified == 0 {
            missing.push(
                "the verification ledger has no row with the status verified or re-executed"
                    .to_string(),
            );
        }
        if linter_issues > 0 {
            missing.push(format!(
                "the linter reports {} issue(s) on the specification",
                linter_issues
            ));
        }
        out.push(Discharge {
            id: obligation.id.clone(),
            priority: obligation.priority.clone(),
            title: obligation.title.clone(),
            discharged: missing.is_empty(),
            missing,
        });
    }
    out
}

/// The entry point of the subcommand: validate one file of the package.
pub fn dispatch(args: &[String]) -> i32 {
    let Some(path) = args.first() else {
        eprintln!("usage: megadaemon-core re-record validate <entry.json|record.json>");
        return 2;
    };
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cannot read {}: {}", path, e);
            return 2;
        }
    };
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("the file is not valid JSON: {}", e);
            return 2;
        }
    };
    let is_record = value.get("verdict").is_some();
    if is_record {
        match serde_json::from_value::<VerificationRecord>(value) {
            Ok(record) => {
                let errors = record.validate();
                let report = serde_json::json!({
                    "kind": "record",
                    "file": path,
                    "ok": errors.is_empty(),
                    "errors": errors,
                });
                println!("{}", serde_json::to_string(&report).unwrap_or_default());
                if errors.is_empty() {
                    0
                } else {
                    1
                }
            }
            Err(e) => {
                let report = serde_json::json!({
                    "kind": "record",
                    "file": path,
                    "ok": false,
                    "errors": [e.to_string()],
                });
                println!("{}", serde_json::to_string(&report).unwrap_or_default());
                1
            }
        }
    } else {
        match serde_json::from_value::<ScratchpadEntry>(value) {
            Ok(entry) => {
                let errors = entry.validate();
                let report = serde_json::json!({
                    "kind": "scratchpad",
                    "file": path,
                    "ok": errors.is_empty(),
                    "errors": errors,
                });
                println!("{}", serde_json::to_string(&report).unwrap_or_default());
                if errors.is_empty() {
                    0
                } else {
                    1
                }
            }
            Err(e) => {
                let report = serde_json::json!({
                    "kind": "scratchpad",
                    "file": path,
                    "ok": false,
                    "errors": [e.to_string()],
                });
                println!("{}", serde_json::to_string(&report).unwrap_or_default());
                1
            }
        }
    }
}
