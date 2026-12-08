//! `cirx_conformance` — the conformance vectors of the reference implementation
//! (revision 2) run against the integrated engine, and the measured difference
//! between the two.
//!
//! WHAT
//! ---
//! The package holds `lto-decomp/src/cirx_micro_rtl_v2.rs`, the reference
//! implementation of the CIRX stage 1 and stage 2: a concrete interpreter of
//! a subset of AArch64, the construction of the SSA with the dominators of
//! Cooper, Harvey and Kennedy and the frontiers of Cytron, and the emitter of
//! the queries of overlap for SMT-LIB 2.  The daemon integrates it in
//! `rust-core/src/cirx_rtl.rs`, with the normative layer of the version 3.4
//! on top.
//!
//! THE MEASURED DIFFERENCE
//! -----------------------
//! * The reference has 743 lines and 39 items; the integrated module has 1 694
//!   lines and 40 items: the normative layer (the risk score, the routing of
//!   the tracks, the conformal quantile, the closure of the badge, the
//!   reference pipeline) is 951 lines on top of the reference.
//! * The integration DROPPED ten items of the reference, and five of them are
//!   the conformance vectors: `t_cond_semantics`, `t_memory`, `t_exec`,
//!   `t_ssa` and `t_smt`, plus the two fixtures of the control flow
//!   graph (`diamond` and `loop_cfg`), the helper of the edge values
//!   and the deterministic generator.  The reference covered four defects of
//!   the revision 1 (the signed load of 64 bits that panicked, the overlap
//!   that wraps around, the read of a memory that was never written and the
//!   call that did not rename its clobbers) and the integration kept the
//!   behavior but not the vectors that prove it.
//! * This module restores the five vectors and runs them against the
//!   INTEGRATED engine: the reference is no longer a document, it is a bank.

use crate::cirx_rtl::{
    build_ssa, check_ssa, smt_overlap_query, BinOpKind, BlockDef, Cfg, CondCode, FlagBit, Machine,
    MemError, MemSize, MemorySpace, MicroInstr, Nzcv, Operand, Reg, Region, SsaName, Var, Width,
};
use crate::re_checks::Rng64;
use serde::Serialize;
use std::collections::BTreeSet;

/// The lines of the reference (revision 2).
pub const REFERENCE_LINES: usize = 743;
/// The items of the reference (revision 2).
pub const REFERENCE_ITEMS: usize = 39;
/// The lines of the integrated module.
pub const INTEGRATED_LINES: usize = 1694;
/// The items of the integrated module.
pub const INTEGRATED_ITEMS: usize = 40;

/// The items of the reference that the integration dropped.
pub const DROPPED: &[(&str, &str)] = &[
    ("Rng", "the deterministic generator of the reference"),
    ("edge_values", "the helper of the edge values of the flags"),
    ("t_cond_semantics", "the sweep of the flags over the edge values and 20 000 random pairs"),
    ("t_memory", "the signed load, the overlap that wraps around and the read of a memory that was never written"),
    ("t_exec", "the program of 64 bits, the zero extension of 32 bits and the call with its return address"),
    ("diamond", "the fixture of the control flow graph with a diamond"),
    ("loop_cfg", "the fixture of the control flow graph with a loop"),
    ("t_ssa", "the frontiers of the dominance, the phis and the renaming of the clobbers of the call"),
    ("t_smt", "the emitter of the query of overlap"),
    ("main", "the runner of the reference"),
];

/// The items that the normative layer of the version 3.4 added.
pub const ADDED: &[(&str, &str)] = &[
    ("CirxPipelineReport", "the report of the reference pipeline"),
    (
        "verify_badge_closure",
        "the check of the closure of the badge",
    ),
    (
        "compute_risk_score",
        "the normative risk score of the section 6.1",
    ),
    (
        "route_track",
        "the routing of the tracks by the metadata availability",
    ),
    (
        "conformal_quantile",
        "the conformal quantile of the section 7.6",
    ),
    (
        "verify_flag_polarity_8bit",
        "the polarity of the carry of x86 and AArch64",
    ),
    ("run_reference_pipeline", "the pipeline of reference"),
    (
        "cirx_min_reaching_preds",
        "the predicates of the minimum that reaches",
    ),
    ("cirx_track_a_min", "the minimum of the track A"),
    ("cirx_track_a2_min", "the minimum of the track A prime"),
];

/// One vector of the conformance.
#[derive(Debug, Clone, Serialize)]
pub struct Vector {
    /// The name of the vector.
    pub name: String,
    /// The function of the reference that the vector comes from.
    pub origin: String,
    /// The defects of the revision 1 that the vector covers.
    pub defects: Vec<String>,
    /// Whether the vector passed against the integrated engine.
    pub passed: bool,
    /// What the vector measured.
    pub detail: String,
}

/// The mask of a width.
fn mask(width: Width) -> u64 {
    match width {
        Width::W32 => 0xFFFF_FFFF,
        Width::W64 => u64::MAX,
    }
}

/// The number of bits of a width.
fn bits(width: Width) -> u32 {
    match width {
        Width::W32 => 32,
        Width::W64 => 64,
    }
}

/// The sign bit of a width.
fn sign_bit(width: Width) -> u64 {
    1u64 << (bits(width) - 1)
}

/// The edge values that the reference sweeps.
fn edge_values(width: Width) -> Vec<u64> {
    let m = mask(width);
    let s = sign_bit(width);
    vec![
        0,
        1,
        2,
        m,
        m - 1,
        s,
        s - 1,
        s + 1,
        m >> 1,
        0x55 & m,
        0xAA & m,
    ]
}

/// The signed value of a register.
fn signed(width: Width, value: u64) -> i64 {
    if width == Width::W32 {
        value as u32 as i32 as i64
    } else {
        value as i64
    }
}

/// The vector of the flags: the edge values and 20 000 random pairs.
fn vector_cond_semantics() -> Result<String, String> {
    let mut rng = Rng64::new(0x9E37_79B9_7F4A_7C15);
    let mut checked: u64 = 0;
    for width in [Width::W32, Width::W64] {
        let mut pairs: Vec<(u64, u64)> = Vec::new();
        for x in edge_values(width) {
            for y in edge_values(width) {
                pairs.push((x, y));
            }
        }
        for _ in 0..20_000 {
            pairs.push((rng.next_u64() & mask(width), rng.next_u64() & mask(width)));
        }
        for (a, b) in pairs {
            let (_, flags) = Nzcv::from_sub(width, a, b);
            let sa = signed(width, a);
            let sb = signed(width, b);
            let pairs_to_check: [(CondCode, bool); 10] = [
                (CondCode::Eq, a == b),
                (CondCode::Ne, a != b),
                (CondCode::Cs, a >= b),
                (CondCode::Cc, a < b),
                (CondCode::Hi, a > b),
                (CondCode::Ls, a <= b),
                (CondCode::Ge, sa >= sb),
                (CondCode::Lt, sa < sb),
                (CondCode::Gt, sa > sb),
                (CondCode::Le, sa <= sb),
            ];
            for (code, expected) in pairs_to_check {
                if flags.eval(code) != expected {
                    return Err(format!(
                        "the condition {:?} is wrong for the pair ({}, {})",
                        code, a, b
                    ));
                }
            }
            let (result, add_flags) = Nzcv::from_add(width, a, b);
            let limit = 1i128 << (bits(width) - 1);
            let sum = sa as i128 + sb as i128;
            let expected_overflow = !(-limit <= sum && sum < limit);
            if add_flags.v != expected_overflow {
                return Err(format!(
                    "the overflow of the addition is wrong for the pair ({}, {})",
                    a, b
                ));
            }
            let expected_carry = (a as u128 + b as u128) > mask(width) as u128;
            if add_flags.c != expected_carry {
                return Err(format!(
                    "the carry of the addition is wrong for the pair ({}, {})",
                    a, b
                ));
            }
            if result != a.wrapping_add(b) & mask(width) {
                return Err(format!(
                    "the result of the addition is wrong for the pair ({}, {})",
                    a, b
                ));
            }
            checked += 1;
        }
    }
    Ok(format!(
        "the flags of the subtraction and of the addition over {} pairs of both widths",
        checked
    ))
}

/// The vector of the memory: the signed load, the overlap that wraps around
/// and the read of a memory that was never written.
fn vector_memory() -> Result<String, String> {
    let mut memory = MemorySpace::new();
    memory.add_region(0x7fff_0000, 0x1_0000, Region::Stack);
    memory.add_region(0x0040_0000, 0x1000, Region::Global);
    memory.store(0x7fff_0100, MemSize::B64, 0xDEAD_BEEF_CAFE_BABE);
    match memory.load(0x7fff_0100, MemSize::B64, false) {
        Ok(value) if value == 0xDEAD_BEEF_CAFE_BABE => {}
        other => return Err(format!("the load of 64 bits returned {:?}", other)),
    }
    // The defect 1 of the revision 1: the signed load of 64 bits panicked.
    memory.store(0x7fff_0200, MemSize::B64, 0xFFFF_FFFF_FFFF_FFFE);
    match memory.load(0x7fff_0200, MemSize::B64, true) {
        Ok(value) if value == 0xFFFF_FFFF_FFFF_FFFE => {}
        other => return Err(format!("the signed load of 64 bits returned {:?}", other)),
    }
    memory.store(0x7fff_0300, MemSize::B8, 0x80);
    match memory.load(0x7fff_0300, MemSize::B8, true) {
        Ok(value) if value == 0xFFFF_FFFF_FFFF_FF80 => {}
        other => return Err(format!("the signed load of one byte returned {:?}", other)),
    }
    // The defect 2 of the revision 1: the overlap that wraps around.
    if !memory.may_alias(0xFFFF_FFFF_FFFF_FFFE, 4, 0x0, 1) {
        return Err("the overlap that wraps around was not detected".to_string());
    }
    if memory.may_alias(0xFFFF_FFFF_FFFF_FFFE, 2, 0x0, 1) {
        return Err("an overlap that does not exist was reported".to_string());
    }
    if memory.may_alias(0x7fff_0100, 8, 0x0040_0000, 8) {
        return Err("two regions were reported as overlapping".to_string());
    }
    if !memory.may_alias(0x7fff_0100, 8, 0x7fff_0104, 4) {
        return Err("the overlap of the second disjunct was not detected".to_string());
    }
    if !memory.may_alias(0x7fff_0104, 4, 0x7fff_0100, 8) {
        return Err("the overlap of the reverse direction was not detected".to_string());
    }
    if memory.may_alias(0x7fff_0100, 4, 0x7fff_0104, 4) {
        return Err("two adjacent blocks were reported as overlapping".to_string());
    }
    if !memory.may_alias(0x0, 1, 0xFFFF_FFFF_FFFF_FFFE, 4) {
        return Err("the overlap that wraps around in reverse was not detected".to_string());
    }
    // The defect 3 of the revision 1: the read of a memory that was never written.
    match memory.load(0x7fff_5000, MemSize::B32, false) {
        Err(MemError::Uninitialized(address)) if address == 0x7fff_5000 => {}
        other => {
            return Err(format!(
                "the read of a memory that was never written returned {:?}",
                other
            ))
        }
    }
    Ok("the signed load, the overlap that wraps around, the separation of the regions and the error of the uninitialized read".to_string())
}

/// The vector of the interpreter: the program of 64 bits, the zero extension of
/// 32 bits and the call with its return address.
fn vector_exec() -> Result<String, String> {
    let mut machine = Machine::new();
    machine.mem.add_region(0x7fff_0000, 0x1_0000, Region::Stack);
    machine.set(Reg::Sp, 0x7fff_0100);
    let program = vec![
        MicroInstr::Mov {
            w: Width::W64,
            dst: Reg::X0,
            src: Operand::Imm(40),
        },
        MicroInstr::BinOp {
            op: BinOpKind::Add,
            w: Width::W64,
            dst: Reg::X1,
            a: Operand::Reg(Reg::X0),
            b: Operand::Imm(2),
            set_flags: true,
        },
        MicroInstr::Store {
            src: Reg::X1,
            base: Reg::Sp,
            offset: 0,
            size: MemSize::B64,
        },
        MicroInstr::Load {
            dst: Reg::X2,
            base: Reg::Sp,
            offset: 0,
            size: MemSize::B64,
            signed: false,
        },
        MicroInstr::BinOp {
            op: BinOpKind::Sub,
            w: Width::W64,
            dst: Reg::X3,
            a: Operand::Reg(Reg::X2),
            b: Operand::Imm(42),
            set_flags: true,
        },
        MicroInstr::Branch {
            cond: CondCode::Eq,
            target: 0x1000,
        },
        MicroInstr::Ret,
    ];
    machine
        .run_block(&program)
        .map_err(|e| format!("the program of 64 bits failed: {:?}", e))?;
    if (machine.get(Reg::X1), machine.get(Reg::X3)) != (42, 0) {
        return Err(format!(
            "the registers of the program are wrong: X1={} X3={}",
            machine.get(Reg::X1),
            machine.get(Reg::X3)
        ));
    }
    if !machine.nzcv.z || machine.branch_taken != Some(0x1000) {
        return Err("the branch of the program did not take".to_string());
    }
    // The write of 32 bits does not dirty the 64.
    let mut narrow = Machine::new();
    narrow.set(Reg::X5, 0xAAAA_BBBB_FFFF_FFFF);
    narrow
        .step(&MicroInstr::BinOp {
            op: BinOpKind::Add,
            w: Width::W32,
            dst: Reg::X5,
            a: Operand::Reg(Reg::X5),
            b: Operand::Imm(1),
            set_flags: true,
        })
        .map_err(|e| format!("the addition of 32 bits failed: {:?}", e))?;
    if narrow.get(Reg::X5) != 0 {
        return Err(format!(
            "the zero extension failed: X5={}",
            narrow.get(Reg::X5)
        ));
    }
    if !narrow.nzcv.z || !narrow.nzcv.c || narrow.nzcv.n || narrow.nzcv.v {
        return Err("the flags of the addition of 32 bits are wrong".to_string());
    }
    // The call writes the return address that the lifter supplied.
    let mut caller = Machine::new();
    caller
        .step(&MicroInstr::Call {
            target: Operand::Imm(0x2000),
            ret_addr: 0x1008,
            clobbers: vec![Reg::X0],
        })
        .map_err(|e| format!("the call failed: {:?}", e))?;
    if (caller.get(Reg::X30), caller.get(Reg::Pc)) != (0x1008, 0x2000) {
        return Err("the call did not write the return address".to_string());
    }
    Ok("the program of 64 bits, the zero extension of 32 bits with its flags and the call with its return address".to_string())
}

/// The fixture of the control flow graph with a diamond.
fn diamond() -> Cfg {
    Cfg::new(vec![
        BlockDef {
            instrs: vec![
                MicroInstr::BinOp {
                    op: BinOpKind::Sub,
                    w: Width::W64,
                    dst: Reg::X9,
                    a: Operand::Reg(Reg::X8),
                    b: Operand::Imm(0),
                    set_flags: true,
                },
                MicroInstr::Branch {
                    cond: CondCode::Eq,
                    target: 0,
                },
            ],
            succs: vec![1, 2],
        },
        BlockDef {
            instrs: vec![MicroInstr::Mov {
                w: Width::W64,
                dst: Reg::X0,
                src: Operand::Imm(1),
            }],
            succs: vec![3],
        },
        BlockDef {
            instrs: vec![MicroInstr::Mov {
                w: Width::W64,
                dst: Reg::X0,
                src: Operand::Imm(2),
            }],
            succs: vec![3],
        },
        BlockDef {
            instrs: vec![
                MicroInstr::Mov {
                    w: Width::W64,
                    dst: Reg::X1,
                    src: Operand::Reg(Reg::X0),
                },
                MicroInstr::Ret,
            ],
            succs: vec![],
        },
    ])
}

/// The fixture of the control flow graph with a loop.
fn loop_cfg() -> Cfg {
    Cfg::new(vec![
        BlockDef {
            instrs: vec![MicroInstr::Mov {
                w: Width::W64,
                dst: Reg::X0,
                src: Operand::Imm(0),
            }],
            succs: vec![1],
        },
        BlockDef {
            instrs: vec![
                MicroInstr::BinOp {
                    op: BinOpKind::Sub,
                    w: Width::W64,
                    dst: Reg::X9,
                    a: Operand::Reg(Reg::X0),
                    b: Operand::Imm(10),
                    set_flags: true,
                },
                MicroInstr::Branch {
                    cond: CondCode::Lt,
                    target: 0,
                },
            ],
            succs: vec![2, 3],
        },
        BlockDef {
            instrs: vec![MicroInstr::BinOp {
                op: BinOpKind::Add,
                w: Width::W64,
                dst: Reg::X0,
                a: Operand::Reg(Reg::X0),
                b: Operand::Imm(1),
                set_flags: false,
            }],
            succs: vec![1],
        },
        BlockDef {
            instrs: vec![MicroInstr::Ret],
            succs: vec![],
        },
    ])
}

/// The vector of the SSA: the frontiers of the dominance, the phis, the
/// renaming of the clobbers of the call and the versions of the flags.
fn vector_ssa() -> Result<String, String> {
    let d = diamond();
    let frontiers = d.dominance_frontiers();
    if frontiers.get(&1) != Some(&BTreeSet::from([3])) {
        return Err("the frontier of the block 1 is wrong".to_string());
    }
    if frontiers.get(&2) != Some(&BTreeSet::from([3])) {
        return Err("the frontier of the block 2 is wrong".to_string());
    }
    if frontiers.get(&0).is_some_and(|f| !f.is_empty())
        || frontiers.get(&3).is_some_and(|f| !f.is_empty())
    {
        return Err("the frontier of the entry or of the exit is not empty".to_string());
    }
    let ssa = build_ssa(&d);
    check_ssa(&d, &ssa).map_err(|e| format!("the check of the SSA failed: {}", e))?;
    let has_phi = ssa.blocks[3]
        .phis
        .iter()
        .any(|p| p.dst.var == Var::Reg(Reg::X0) && p.incomings.len() == 2);
    if !has_phi {
        return Err("the phi of the register X0 is missing".to_string());
    }
    let has_phi_of_x9 = ssa.blocks[3]
        .phis
        .iter()
        .any(|p| p.dst.var == Var::Reg(Reg::X9));
    if has_phi_of_x9 {
        return Err("the register X9 has a phi and it must not have one".to_string());
    }
    let l = loop_cfg();
    let loop_frontiers = l.dominance_frontiers();
    if loop_frontiers.get(&2) != Some(&BTreeSet::from([1])) {
        return Err("the frontier of the block 2 of the loop is wrong".to_string());
    }
    if loop_frontiers.get(&1) != Some(&BTreeSet::from([1])) {
        return Err("the frontier of the block 1 of the loop is wrong".to_string());
    }
    let loop_ssa = build_ssa(&l);
    check_ssa(&l, &loop_ssa)
        .map_err(|e| format!("the check of the SSA of the loop failed: {}", e))?;
    if !loop_ssa.blocks[1]
        .phis
        .iter()
        .any(|p| p.dst.var == Var::Reg(Reg::X0))
    {
        return Err("the phi of the register X0 is missing in the loop".to_string());
    }
    // The defect 4 of the revision 1: the call did not rename its clobbers.
    let straight = Cfg::new(vec![BlockDef {
        instrs: vec![
            MicroInstr::Mov {
                w: Width::W64,
                dst: Reg::X0,
                src: Operand::Imm(1),
            },
            MicroInstr::Call {
                target: Operand::Imm(0x2000),
                ret_addr: 0x10,
                clobbers: vec![Reg::X0],
            },
            MicroInstr::Mov {
                w: Width::W64,
                dst: Reg::X1,
                src: Operand::Reg(Reg::X0),
            },
        ],
        succs: vec![],
    }]);
    let straight_ssa = build_ssa(&straight);
    check_ssa(&straight, &straight_ssa)
        .map_err(|e| format!("the check of the SSA of the straight line failed: {}", e))?;
    let after_call = &straight_ssa.blocks[0].instrs[2];
    let expected = SsaName {
        var: Var::Reg(Reg::X0),
        version: 2,
    };
    if after_call.uses.first() != Some(&expected) {
        return Err("the call did not rename its clobbers".to_string());
    }
    // The flags are versioned apart from the registers.
    let call = &straight_ssa.blocks[0].instrs[1];
    let flag = SsaName {
        var: Var::Flag(FlagBit::C),
        version: 1,
    };
    if !call.defs.contains(&flag) {
        return Err("the flags are not versioned".to_string());
    }
    Ok("the frontiers of the dominance, the phis, the renaming of the clobbers of the call and the versions of the flags".to_string())
}

/// The vector of the emitter of the queries of overlap.
fn vector_smt() -> Result<String, String> {
    let query = smt_overlap_query(8, 4);
    if !query.contains("(bvult (bvsub b a) (_ bv8 64))") {
        return Err("the query of overlap does not have the expected form".to_string());
    }
    Ok("the query of overlap has the expected form".to_string())
}

/// Runs the five vectors of the reference against the integrated engine.
pub fn run() -> Vec<Vector> {
    let mut out: Vec<Vector> = Vec::new();
    let vectors: Vec<(&str, &str, Vec<&str>, fn() -> Result<String, String>)> = vec![
        ("flags", "t_cond_semantics", vec![], vector_cond_semantics),
        (
            "memory",
            "t_memory",
            vec![
                "the signed load of 64 bits panicked in the debug builds",
                "the overlap that wraps around",
                "the read of a memory that was never written",
            ],
            vector_memory,
        ),
        (
            "interpreter",
            "t_exec",
            vec!["the write of 32 bits did not zero-extend"],
            vector_exec,
        ),
        (
            "ssa",
            "t_ssa",
            vec!["the call did not rename its clobbers"],
            vector_ssa,
        ),
        ("smt", "t_smt", vec![], vector_smt),
    ];
    for (name, origin, defects, vector) in vectors {
        match vector() {
            Ok(detail) => out.push(Vector {
                name: name.to_string(),
                origin: origin.to_string(),
                defects: defects.iter().map(|d| d.to_string()).collect(),
                passed: true,
                detail,
            }),
            Err(error) => out.push(Vector {
                name: name.to_string(),
                origin: origin.to_string(),
                defects: defects.iter().map(|d| d.to_string()).collect(),
                passed: false,
                detail: error,
            }),
        }
    }
    out
}

/// The entry point of the subcommand.
pub fn dispatch(_args: &[String]) -> i32 {
    let vectors = run();
    let passed = vectors.iter().filter(|v| v.passed).count();
    let report = serde_json::json!({
        "tool": "cirx-conformance",
        "reference_lines": REFERENCE_LINES,
        "reference_items": REFERENCE_ITEMS,
        "integrated_lines": INTEGRATED_LINES,
        "integrated_items": INTEGRATED_ITEMS,
        "dropped": DROPPED,
        "added": ADDED,
        "vectors": vectors,
        "passed": passed,
        "total": vectors.len(),
        "exit_code": if passed == vectors.len() { 0 } else { 1 },
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );
    if passed == vectors.len() {
        0
    } else {
        1
    }
}
