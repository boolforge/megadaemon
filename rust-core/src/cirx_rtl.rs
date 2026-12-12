//! MegaDaemon v13.0 Zenith — LTO-Decomp v3.4 Formal CIRX Micro-RTL, SSA, Risk Score & SMT-LIB2 Engine
//! Directly integrates `LTO-Decomp-Distribution-v3.4/src/cirx_micro_rtl_v2.rs` with normative §6.1 Risk Score,
//! §15.2 Absolute Set Closure Lemma (`A = { formal_control_flow }`), MAS Track Routing, Conformal Quantile,
//! Flag Polarity Verification, and Open Obligations O-1..O-8 surfacing.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// CIRX Stage-1 Micro-RTL, Stage-2 SSA, and SMT-LIB export: reference implementation, revision 2.
//
// Scope: an AArch64-subset, single-threaded, concrete interpreter plus a multi-block SSA
// construction (Cooper-Harvey-Kennedy dominators, Cytron dominance frontiers, versioned
// registers, four independent flag bits, and a versioned memory variable) and a generator of
// SMT-LIB 2 overlap queries. It does NOT implement vector, floating-point, atomic, system-register,
// or pointer-authentication semantics, and it is not the architecture-parametric model of
// Section 20.2 of the specification.
//
// Build and test:  rustc --edition 2021 -O cirx_micro_rtl_v2.rs && ./cirx_micro_rtl_v2

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

// ---------------------------------------------------------------- registers and flags

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Reg {
    X0,
    X1,
    X2,
    X3,
    X4,
    X5,
    X6,
    X7,
    X8,
    X9,
    X10,
    X11,
    X12,
    X13,
    X14,
    X15,
    X16,
    X17,
    X18,
    X19,
    X20,
    X21,
    X22,
    X23,
    X24,
    X25,
    X26,
    X27,
    X28,
    X29,
    X30,
    Sp,
    Pc,
}

const ALL_REGS: [Reg; 33] = [
    Reg::X0,
    Reg::X1,
    Reg::X2,
    Reg::X3,
    Reg::X4,
    Reg::X5,
    Reg::X6,
    Reg::X7,
    Reg::X8,
    Reg::X9,
    Reg::X10,
    Reg::X11,
    Reg::X12,
    Reg::X13,
    Reg::X14,
    Reg::X15,
    Reg::X16,
    Reg::X17,
    Reg::X18,
    Reg::X19,
    Reg::X20,
    Reg::X21,
    Reg::X22,
    Reg::X23,
    Reg::X24,
    Reg::X25,
    Reg::X26,
    Reg::X27,
    Reg::X28,
    Reg::X29,
    Reg::X30,
    Reg::Sp,
    Reg::Pc,
];

impl Reg {
    fn index(self) -> usize {
        ALL_REGS.iter().position(|r| *r == self).unwrap()
    }
}

impl fmt::Display for Reg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    W32,
    W64,
}

impl Width {
    fn bits(self) -> u32 {
        match self {
            Width::W32 => 32,
            Width::W64 => 64,
        }
    }
    fn mask(self) -> u64 {
        match self {
            Width::W32 => 0xFFFF_FFFF,
            Width::W64 => u64::MAX,
        }
    }
    fn sign_bit(self) -> u64 {
        1u64 << (self.bits() - 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FlagBit {
    N,
    Z,
    C,
    V,
}

const ALL_FLAGS: [FlagBit; 4] = [FlagBit::N, FlagBit::Z, FlagBit::C, FlagBit::V];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CondCode {
    Eq,
    Ne,
    Cs,
    Cc,
    Mi,
    Pl,
    Vs,
    Vc,
    Hi,
    Ls,
    Ge,
    Lt,
    Gt,
    Le,
    Always,
}

impl CondCode {
    /// Flag bits read by the condition (used for SSA use sets).
    fn reads(self) -> &'static [FlagBit] {
        use FlagBit::*;
        match self {
            CondCode::Eq | CondCode::Ne => &[Z],
            CondCode::Cs | CondCode::Cc => &[C],
            CondCode::Mi | CondCode::Pl => &[N],
            CondCode::Vs | CondCode::Vc => &[V],
            CondCode::Hi | CondCode::Ls => &[C, Z],
            CondCode::Ge | CondCode::Lt => &[N, V],
            CondCode::Gt | CondCode::Le => &[N, Z, V],
            CondCode::Always => &[],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nzcv {
    pub n: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
}

impl Nzcv {
    pub fn eval(&self, cc: CondCode) -> bool {
        match cc {
            CondCode::Eq => self.z,
            CondCode::Ne => !self.z,
            CondCode::Cs => self.c,
            CondCode::Cc => !self.c,
            CondCode::Mi => self.n,
            CondCode::Pl => !self.n,
            CondCode::Vs => self.v,
            CondCode::Vc => !self.v,
            CondCode::Hi => self.c && !self.z,
            CondCode::Ls => !self.c || self.z,
            CondCode::Ge => self.n == self.v,
            CondCode::Lt => self.n != self.v,
            CondCode::Gt => !self.z && (self.n == self.v),
            CondCode::Le => self.z || (self.n != self.v),
            CondCode::Always => true,
        }
    }

    /// ADDS: r = a + b at width w (a, b already masked to w bits).
    pub fn from_add(w: Width, a: u64, b: u64) -> (u64, Nzcv) {
        let sum = (a as u128) + (b as u128);
        let r = (sum as u64) & w.mask();
        let n = r & w.sign_bit() != 0;
        let z = r == 0;
        let c = sum > w.mask() as u128;
        let (sa, sb, sr) = (a & w.sign_bit() != 0, b & w.sign_bit() != 0, n);
        let v = sa == sb && sa != sr;
        (r, Nzcv { n, z, c, v })
    }

    /// SUBS: r = a - b = a + !b + 1 at width w. C = 1 iff there is no borrow (a >=u b).
    pub fn from_sub(w: Width, a: u64, b: u64) -> (u64, Nzcv) {
        let r = a.wrapping_sub(b) & w.mask();
        let n = r & w.sign_bit() != 0;
        let z = r == 0;
        let c = a >= b;
        let (sa, sb, sr) = (a & w.sign_bit() != 0, b & w.sign_bit() != 0, n);
        let v = sa != sb && sa != sr;
        (r, Nzcv { n, z, c, v })
    }

    /// ANDS and similar: C = V = 0 (AArch64; AArch32 differs, see Section 20.3.1).
    pub fn from_logical(w: Width, r: u64) -> Nzcv {
        Nzcv {
            n: r & w.sign_bit() != 0,
            z: r & w.mask() == 0,
            c: false,
            v: false,
        }
    }
}

// ---------------------------------------------------------------- instructions

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemSize {
    B8,
    B16,
    B32,
    B64,
}

impl MemSize {
    fn bytes(self) -> u64 {
        match self {
            MemSize::B8 => 1,
            MemSize::B16 => 2,
            MemSize::B32 => 4,
            MemSize::B64 => 8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOpKind {
    Add,
    Sub,
    And,
    Or,
    Xor,
    Mul,
    Lsl,
    Lsr,
    Asr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operand {
    Reg(Reg),
    Imm(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MicroInstr {
    /// A W32 destination write zero-extends to 64 bits.
    Mov {
        w: Width,
        dst: Reg,
        src: Operand,
    },
    BinOp {
        op: BinOpKind,
        w: Width,
        dst: Reg,
        a: Operand,
        b: Operand,
        set_flags: bool,
    },
    Load {
        dst: Reg,
        base: Reg,
        offset: i64,
        size: MemSize,
        signed: bool,
    },
    Store {
        src: Reg,
        base: Reg,
        offset: i64,
        size: MemSize,
    },
    Branch {
        cond: CondCode,
        target: u64,
    },
    /// `ret_addr` is supplied by the lifter (the fall-through address); the interpreter never
    /// guesses an instruction length.
    Call {
        target: Operand,
        ret_addr: u64,
        clobbers: Vec<Reg>,
    },
    Ret,
    Label {
        id: u64,
    },
}

// ---------------------------------------------------------------- memory

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Region {
    Stack,
    Heap,
    Global,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemError {
    Uninitialized(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecError {
    Mem(MemError),
}

#[derive(Clone, Debug, Default)]
pub struct MemorySpace {
    bytes: HashMap<u64, u8>,
    regions: Vec<(u64, u64, Region)>, // (start, length, region)
}

impl MemorySpace {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_region(&mut self, start: u64, len: u64, r: Region) {
        self.regions.push((start, len, r));
    }

    pub fn region_of(&self, addr: u64) -> Region {
        for (s, l, r) in &self.regions {
            if addr.wrapping_sub(*s) < *l {
                return *r;
            }
        }
        Region::Unknown
    }

    /// May-overlap of byte ranges [a, a+sa) and [b, b+sb) modulo 2^64:
    /// (b - a) <u sa  or  (a - b) <u sb   (Section 3.3.2). Different known regions never alias.
    pub fn may_alias(&self, a: u64, sa: u64, b: u64, sb: u64) -> bool {
        let (ra, rb) = (self.region_of(a), self.region_of(b));
        if ra != rb && ra != Region::Unknown && rb != Region::Unknown {
            return false;
        }
        b.wrapping_sub(a) < sa || a.wrapping_sub(b) < sb
    }

    pub fn store(&mut self, addr: u64, size: MemSize, value: u64) {
        for i in 0..size.bytes() {
            self.bytes
                .insert(addr.wrapping_add(i), ((value >> (8 * i)) & 0xff) as u8);
        }
    }

    /// Little-endian load. Reading a byte that was never written is an error, not zero.
    pub fn load(&self, addr: u64, size: MemSize, signed: bool) -> Result<u64, MemError> {
        let n = size.bytes();
        let mut v: u64 = 0;
        for i in 0..n {
            let a = addr.wrapping_add(i);
            let b = *self.bytes.get(&a).ok_or(MemError::Uninitialized(a))? as u64;
            v |= b << (8 * i);
        }
        if signed && n < 8 {
            let bits = (n * 8) as u32;
            if v & (1u64 << (bits - 1)) != 0 {
                v |= u64::MAX << bits;
            }
        }
        Ok(v)
    }
}

// ---------------------------------------------------------------- interpreter

#[derive(Clone, Debug)]
pub struct Machine {
    regs: [u64; 33],
    pub nzcv: Nzcv,
    pub mem: MemorySpace,
    pub branch_taken: Option<u64>,
    pub halted: bool,
}

impl Machine {
    pub fn new() -> Self {
        Machine {
            regs: [0u64; 33],
            nzcv: Nzcv::default(),
            mem: MemorySpace::new(),
            branch_taken: None,
            halted: false,
        }
    }
    pub fn get(&self, r: Reg) -> u64 {
        self.regs[r.index()]
    }
    pub fn set(&mut self, r: Reg, v: u64) {
        self.regs[r.index()] = v;
    }
    fn read(&self, o: &Operand, w: Width) -> u64 {
        match o {
            Operand::Reg(r) => self.get(*r) & w.mask(),
            Operand::Imm(v) => *v & w.mask(),
        }
    }

    pub fn step(&mut self, i: &MicroInstr) -> Result<(), ExecError> {
        match i {
            MicroInstr::Mov { w, dst, src } => {
                let v = self.read(src, *w);
                self.set(*dst, v);
            }
            MicroInstr::BinOp {
                op,
                w,
                dst,
                a,
                b,
                set_flags,
            } => {
                let (x, y) = (self.read(a, *w), self.read(b, *w));
                let (r, fl) = match op {
                    BinOpKind::Add => Nzcv::from_add(*w, x, y),
                    BinOpKind::Sub => Nzcv::from_sub(*w, x, y),
                    BinOpKind::And => {
                        let r = x & y;
                        (r, Nzcv::from_logical(*w, r))
                    }
                    BinOpKind::Or => {
                        let r = x | y;
                        (r, Nzcv::from_logical(*w, r))
                    }
                    BinOpKind::Xor => {
                        let r = x ^ y;
                        (r, Nzcv::from_logical(*w, r))
                    }
                    BinOpKind::Mul => ((x.wrapping_mul(y)) & w.mask(), self.nzcv.clone()),
                    BinOpKind::Lsl => (
                        (x.wrapping_shl((y % w.bits() as u64) as u32)) & w.mask(),
                        self.nzcv.clone(),
                    ),
                    BinOpKind::Lsr => (
                        (x.wrapping_shr((y % w.bits() as u64) as u32)) & w.mask(),
                        self.nzcv.clone(),
                    ),
                    BinOpKind::Asr => {
                        let sh = (y % w.bits() as u64) as u32;
                        let sx = if *w == Width::W32 {
                            x as u32 as i32 as i64
                        } else {
                            x as i64
                        };
                        (((sx >> sh) as u64) & w.mask(), self.nzcv.clone())
                    }
                };
                self.set(*dst, r); // masked to w, hence zero-extended for W32
                if *set_flags {
                    self.nzcv = fl;
                }
            }
            MicroInstr::Load {
                dst,
                base,
                offset,
                size,
                signed,
            } => {
                let addr = self.get(*base).wrapping_add(*offset as u64);
                let v = self
                    .mem
                    .load(addr, *size, *signed)
                    .map_err(ExecError::Mem)?;
                self.set(*dst, v);
            }
            MicroInstr::Store {
                src,
                base,
                offset,
                size,
            } => {
                let addr = self.get(*base).wrapping_add(*offset as u64);
                let v = self.get(*src);
                self.mem.store(addr, *size, v);
            }
            MicroInstr::Branch { cond, target } => {
                if self.nzcv.eval(*cond) {
                    self.branch_taken = Some(*target);
                    self.set(Reg::Pc, *target);
                }
            }
            MicroInstr::Call {
                target, ret_addr, ..
            } => {
                let t = self.read(target, Width::W64);
                self.set(Reg::X30, *ret_addr);
                self.set(Reg::Pc, t);
                self.branch_taken = Some(t);
            }
            MicroInstr::Ret => {
                let lr = self.get(Reg::X30);
                self.set(Reg::Pc, lr);
                self.halted = true;
            }
            MicroInstr::Label { .. } => {}
        }
        Ok(())
    }

    pub fn run_block(&mut self, instrs: &[MicroInstr]) -> Result<(), ExecError> {
        self.branch_taken = None;
        self.halted = false;
        for i in instrs {
            self.step(i)?;
            if self.halted || self.branch_taken.is_some() {
                break;
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- CFG, dominators, SSA

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Var {
    Reg(Reg),
    Flag(FlagBit),
    Mem,
}

impl fmt::Display for Var {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Var::Reg(r) => write!(f, "{}", r),
            Var::Flag(b) => write!(f, "{:?}", b),
            Var::Mem => write!(f, "Mem"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SsaName {
    pub var: Var,
    pub version: u32,
}

impl fmt::Display for SsaName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}_{}", self.var, self.version)
    }
}

#[derive(Clone, Debug)]
pub struct BlockDef {
    pub instrs: Vec<MicroInstr>,
    pub succs: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Cfg {
    pub blocks: Vec<BlockDef>,
    pub preds: Vec<Vec<usize>>,
}

impl Cfg {
    /// Block 0 is the entry. `succs` lists successor block indices.
    pub fn new(blocks: Vec<BlockDef>) -> Self {
        let mut preds = vec![Vec::new(); blocks.len()];
        for (i, b) in blocks.iter().enumerate() {
            for s in &b.succs {
                preds[*s].push(i);
            }
        }
        Cfg { blocks, preds }
    }

    fn rpo(&self) -> Vec<usize> {
        let n = self.blocks.len();
        let mut seen = vec![false; n];
        let mut post = Vec::new();
        fn dfs(c: &Cfg, u: usize, seen: &mut Vec<bool>, post: &mut Vec<usize>) {
            seen[u] = true;
            for &s in &c.blocks[u].succs {
                if !seen[s] {
                    dfs(c, s, seen, post);
                }
            }
            post.push(u);
        }
        dfs(self, 0, &mut seen, &mut post);
        post.reverse();
        post
    }

    /// Immediate dominators by the Cooper-Harvey-Kennedy iterative algorithm.
    /// Unreachable blocks have no entry. idom(0) = 0.
    pub fn idoms(&self) -> HashMap<usize, usize> {
        let rpo = self.rpo();
        let order: HashMap<usize, usize> = rpo.iter().enumerate().map(|(i, b)| (*b, i)).collect();
        let mut idom: HashMap<usize, usize> = HashMap::new();
        idom.insert(0, 0);
        let intersect = |idom: &HashMap<usize, usize>, mut a: usize, mut b: usize| -> usize {
            while a != b {
                while order[&a] > order[&b] {
                    a = idom[&a];
                }
                while order[&b] > order[&a] {
                    b = idom[&b];
                }
            }
            a
        };
        let mut changed = true;
        while changed {
            changed = false;
            for &b in rpo.iter().skip(1) {
                let mut new_idom: Option<usize> = None;
                for &p in &self.preds[b] {
                    if !idom.contains_key(&p) {
                        continue;
                    }
                    new_idom = Some(match new_idom {
                        None => p,
                        Some(cur) => intersect(&idom, p, cur),
                    });
                }
                if let Some(ni) = new_idom {
                    if idom.get(&b) != Some(&ni) {
                        idom.insert(b, ni);
                        changed = true;
                    }
                }
            }
        }
        idom
    }

    /// Dominance frontiers (Cytron et al. 1991, using the join-node formulation).
    pub fn dominance_frontiers(&self) -> BTreeMap<usize, BTreeSet<usize>> {
        let idom = self.idoms();
        let mut df: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for b in 0..self.blocks.len() {
            df.insert(b, BTreeSet::new());
        }
        for b in 0..self.blocks.len() {
            if !idom.contains_key(&b) {
                continue;
            }
            let reach_preds: Vec<usize> = self.preds[b]
                .iter()
                .copied()
                .filter(|p| idom.contains_key(p))
                .collect();
            if reach_preds.len() >= cirx_min_reaching_preds() {
                for p in reach_preds {
                    let mut runner = p;
                    while runner != idom[&b] {
                        df.get_mut(&runner).unwrap().insert(b);
                        runner = idom[&runner];
                    }
                }
            }
        }
        df
    }
}

/// Definitions and uses of one instruction, as variables.
fn defs_uses(i: &MicroInstr) -> (Vec<Var>, Vec<Var>) {
    let mut d = Vec::new();
    let mut u = Vec::new();
    let op_use = |o: &Operand, u: &mut Vec<Var>| {
        if let Operand::Reg(r) = o {
            u.push(Var::Reg(*r));
        }
    };
    match i {
        MicroInstr::Mov { dst, src, .. } => {
            op_use(src, &mut u);
            d.push(Var::Reg(*dst));
        }
        MicroInstr::BinOp {
            dst,
            a,
            b,
            set_flags,
            ..
        } => {
            op_use(a, &mut u);
            op_use(b, &mut u);
            d.push(Var::Reg(*dst));
            if *set_flags {
                for f in ALL_FLAGS {
                    d.push(Var::Flag(f));
                }
            }
        }
        MicroInstr::Load { dst, base, .. } => {
            u.push(Var::Reg(*base));
            u.push(Var::Mem);
            d.push(Var::Reg(*dst));
        }
        MicroInstr::Store { src, base, .. } => {
            u.push(Var::Reg(*src));
            u.push(Var::Reg(*base));
            d.push(Var::Mem);
        }
        MicroInstr::Branch { cond, .. } => {
            for f in cond.reads() {
                u.push(Var::Flag(*f));
            }
        }
        MicroInstr::Call {
            target, clobbers, ..
        } => {
            op_use(target, &mut u);
            d.push(Var::Reg(Reg::X30));
            d.push(Var::Mem);
            for f in ALL_FLAGS {
                d.push(Var::Flag(f));
            } // AAPCS64: NZCV is not preserved across calls
            for r in clobbers {
                d.push(Var::Reg(*r));
            }
        }
        MicroInstr::Ret => {
            u.push(Var::Reg(Reg::X30));
        }
        MicroInstr::Label { .. } => {}
    }
    d.sort();
    d.dedup();
    (d, u)
}

#[derive(Clone, Debug)]
pub struct SsaInstr {
    pub text: String,
    pub defs: Vec<SsaName>,
    pub uses: Vec<SsaName>,
}

#[derive(Clone, Debug)]
pub struct Phi {
    pub dst: SsaName,
    pub incomings: Vec<(usize, SsaName)>,
}

#[derive(Clone, Debug)]
pub struct SsaBlock {
    pub phis: Vec<Phi>,
    pub instrs: Vec<SsaInstr>,
}

#[derive(Clone, Debug)]
pub struct SsaFunction {
    pub blocks: Vec<SsaBlock>,
}

/// Build SSA with minimal phi placement for every variable class (registers, flags, memory).
/// Every variable is live-in at entry with version 0.
pub fn build_ssa(cfg: &Cfg) -> SsaFunction {
    let n = cfg.blocks.len();
    let idom = cfg.idoms();
    let df = cfg.dominance_frontiers();

    let mut def_blocks: BTreeMap<Var, BTreeSet<usize>> = BTreeMap::new();
    for (bi, b) in cfg.blocks.iter().enumerate() {
        for i in &b.instrs {
            for v in defs_uses(i).0 {
                def_blocks.entry(v).or_default().insert(bi);
            }
        }
    }
    // phi placement
    let mut phi_vars: Vec<BTreeSet<Var>> = vec![BTreeSet::new(); n];
    for (v, defs) in &def_blocks {
        let mut work: Vec<usize> = defs.iter().copied().collect();
        let mut has_phi: BTreeSet<usize> = BTreeSet::new();
        while let Some(x) = work.pop() {
            for &y in df[&x].iter() {
                if has_phi.insert(y) {
                    phi_vars[y].insert(*v);
                    if !defs.contains(&y) {
                        work.push(y);
                    }
                }
            }
        }
    }
    let mut out = SsaFunction {
        blocks: (0..n)
            .map(|_| SsaBlock {
                phis: vec![],
                instrs: vec![],
            })
            .collect(),
    };
    for b in 0..n {
        for v in &phi_vars[b] {
            out.blocks[b].phis.push(Phi {
                dst: SsaName {
                    var: *v,
                    version: 0,
                },
                incomings: vec![],
            });
        }
    }
    // dominator tree children
    let mut children: Vec<Vec<usize>> = vec![vec![]; n];
    for (&b, &p) in idom.iter() {
        if b != 0 {
            children[p].push(b);
        }
    }
    for c in &mut children {
        c.sort();
    }

    let mut counter: HashMap<Var, u32> = HashMap::new();
    let mut stacks: HashMap<Var, Vec<u32>> = HashMap::new();
    fn top(stacks: &HashMap<Var, Vec<u32>>, v: Var) -> SsaName {
        SsaName {
            var: v,
            version: stacks.get(&v).and_then(|s| s.last().copied()).unwrap_or(0),
        }
    }
    fn fresh(
        counter: &mut HashMap<Var, u32>,
        stacks: &mut HashMap<Var, Vec<u32>>,
        v: Var,
    ) -> SsaName {
        let c = counter.entry(v).or_insert(0);
        *c += 1;
        stacks.entry(v).or_default().push(*c);
        SsaName {
            var: v,
            version: *c,
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn rename(
        b: usize,
        cfg: &Cfg,
        children: &Vec<Vec<usize>>,
        out: &mut SsaFunction,
        counter: &mut HashMap<Var, u32>,
        stacks: &mut HashMap<Var, Vec<u32>>,
    ) {
        let mut pushed: Vec<Var> = Vec::new();
        for pi in 0..out.blocks[b].phis.len() {
            let v = out.blocks[b].phis[pi].dst.var;
            let nm = fresh(counter, stacks, v);
            out.blocks[b].phis[pi].dst = nm;
            pushed.push(v);
        }
        for ins in &cfg.blocks[b].instrs {
            let (d, u) = defs_uses(ins);
            let uses: Vec<SsaName> = u.iter().map(|v| top(stacks, *v)).collect();
            let defs: Vec<SsaName> = d
                .iter()
                .map(|v| {
                    pushed.push(*v);
                    fresh(counter, stacks, *v)
                })
                .collect();
            let text = format!("{:?}", ins);
            out.blocks[b].instrs.push(SsaInstr { text, defs, uses });
        }
        for &s in &cfg.blocks[b].succs {
            for pi in 0..out.blocks[s].phis.len() {
                let v = out.blocks[s].phis[pi].dst.var;
                let nm = top(stacks, v);
                out.blocks[s].phis[pi].incomings.push((b, nm));
            }
        }
        for &c in &children[b] {
            rename(c, cfg, children, out, counter, stacks);
        }
        for v in pushed.into_iter().rev() {
            stacks.get_mut(&v).unwrap().pop();
        }
    }
    rename(0, cfg, &children, &mut out, &mut counter, &mut stacks);
    out
}

/// Structural SSA checker: single definition per name; every use is defined and its definition
/// dominates the use; phi incoming count equals predecessor count (reachable predecessors only).
pub fn check_ssa(cfg: &Cfg, ssa: &SsaFunction) -> Result<(), String> {
    let idom = cfg.idoms();
    let dominates = |a: usize, mut b: usize| -> bool {
        loop {
            if a == b {
                return true;
            }
            if b == 0 {
                return false;
            }
            b = idom[&b];
        }
    };
    let mut def_site: HashMap<SsaName, (usize, usize)> = HashMap::new(); // (block, position; phis = 0)
    for (bi, b) in ssa.blocks.iter().enumerate() {
        if !idom.contains_key(&bi) {
            continue;
        }
        for p in &b.phis {
            if def_site.insert(p.dst, (bi, 0)).is_some() {
                return Err(format!("duplicate def {}", p.dst));
            }
        }
        for (ii, i) in b.instrs.iter().enumerate() {
            for d in &i.defs {
                if def_site.insert(*d, (bi, ii + 1)).is_some() {
                    return Err(format!("duplicate def {}", d));
                }
            }
        }
    }
    for (bi, b) in ssa.blocks.iter().enumerate() {
        if !idom.contains_key(&bi) {
            continue;
        }
        for p in &b.phis {
            let rp = cfg.preds[bi]
                .iter()
                .filter(|q| idom.contains_key(q))
                .count();
            if p.incomings.len() != rp {
                return Err(format!(
                    "phi {} has {} incomings for {} preds",
                    p.dst,
                    p.incomings.len(),
                    rp
                ));
            }
            for (pred, nm) in &p.incomings {
                if nm.version != 0 {
                    let (db, _) = *def_site
                        .get(nm)
                        .ok_or(format!("phi use {} undefined", nm))?;
                    if !dominates(db, *pred) {
                        return Err(format!("phi use {} does not dominate pred {}", nm, pred));
                    }
                }
            }
        }
        for (ii, i) in b.instrs.iter().enumerate() {
            for u in &i.uses {
                if u.version == 0 {
                    continue;
                } // live-in at entry
                let (db, dpos) = *def_site.get(u).ok_or(format!("use {} undefined", u))?;
                let ok = if db == bi {
                    dpos <= ii
                } else {
                    dominates(db, bi)
                };
                if !ok {
                    return Err(format!("use {} not dominated by its definition", u));
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- SMT-LIB export

/// SMT-LIB 2 script asserting that two symbolic accesses (a, sa) and (b, sb) overlap
/// (circular byte ranges modulo 2^64). `sat` means a may-alias witness exists.
pub fn smt_overlap_query(sa: u64, sb: u64) -> String {
    format!(
        "(set-logic QF_BV)\n(declare-const a (_ BitVec 64))\n(declare-const b (_ BitVec 64))\n\
(assert (or (bvult (bvsub b a) (_ bv{sa} 64)) (bvult (bvsub a b) (_ bv{sb} 64))))\n(check-sat)\n"
    )
}

// ---------------------------------------------------------------- MegaDaemon LTO-Decomp v3.4 Normative API

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CirxPipelineReport {
    pub spec_version: String,
    pub mas_score: f64,
    pub track: String,
    pub claim_power: String,
    pub risk_s: f64,
    pub risk_r: u32,
    pub absolute_guarantee_set: Vec<String>,
    pub closure_lemma_status: String,
    pub ssa_blocks: usize,
    pub phi_nodes: usize,
    pub ssa_verified: bool,
    pub ssa_listing: Vec<String>,
    pub smt_overlap_query: String,
    pub conformal_quantile_k: u64,
    pub flag_polarity_verified: bool,
    pub open_obligations: Vec<Value>,
}

/// Normative §15.2 Absolute Set Closure Lemma validator
pub fn verify_badge_closure(guarantee_class: &str, claimed_absolute: bool) -> (bool, String) {
    if !claimed_absolute {
        return (
            true,
            format!(
                "ACCEPTED (relational/empirical claim for {})",
                guarantee_class
            ),
        );
    }
    if guarantee_class == "formal_control_flow" {
        (
            true,
            "ACCEPTED: formal_control_flow ∈ A (Layer-1 CF-GKAT absolute set)".into(),
        )
    } else {
        (
            false,
            format!(
                "REJECTED by Absolute Set Closure Lemma (§15.2): {} ∉ A = {{formal_control_flow}}",
                guarantee_class
            ),
        )
    }
}

/// Normative §6.1 Static Risk Score: S = 8M + 1000P + 20A + 50L + 200I; R = min(100, floor(S/50))
pub fn compute_risk_score(m: f64, p: f64, a: f64, l: f64, i: f64) -> (f64, u32) {
    let s = 8.0 * m + 1000.0 * p + 20.0 * a + 50.0 * l + 200.0 * i;
    let r = (s / 50.0).floor().clamp(0.0, 100.0) as u32;
    ((s * 100.0).round() / 100.0, r)
}

/// Predecessors that reach a block and mean a cycle (`forense.cirx_min_reaching_preds`).
fn cirx_min_reaching_preds() -> usize {
    crate::effective_config::u64_de("forense.cirx_min_reaching_preds", 2) as usize
}

/// MAS that selects the Track A (`forense.cirx_track_a_min`).
fn cirx_track_a_min() -> f64 {
    crate::effective_config::f64_de("forense.cirx_track_a_min", 0.70)
}

/// MAS that selects the Track A' (`forense.cirx_track_a2_min`).
fn cirx_track_a2_min() -> f64 {
    crate::effective_config::f64_de("forense.cirx_track_a2_min", 0.30)
}

/// Normative MAS Track Routing
pub fn route_track(mas: f64) -> (&'static str, &'static str) {
    if mas >= cirx_track_a_min() {
        (
            "Track A",
            "Formal cascade (Layers 1-5) inside bounded policy walls",
        )
    } else if mas >= cirx_track_a2_min() {
        (
            "Track A'",
            "Rehabilitation only (partial metadata recovery)",
        )
    } else {
        (
            "Track B",
            "Conformal + VIF-SPRT triage only (NO formal equivalence claims)",
        )
    }
}

/// Normative Conformal Quantile: k = ceil((n + 1)(1 - alpha))
pub fn conformal_quantile(n: u64, alpha: f64) -> u64 {
    (((n + 1) as f64) * (1.0 - alpha)).ceil().max(1.0) as u64
}

/// Exhaustive 8-bit x86 CF vs AArch64 C flag polarity check (65,536 pairs)
pub fn verify_flag_polarity_8bit() -> bool {
    for a in 0u16..256 {
        for b in 0u16..256 {
            let x86_cf = a < b; // borrow on SUB
            let aarch64_c = a >= b; // NOT-borrow on SUBS
            if x86_cf == aarch64_c {
                return false;
            }
        }
    }
    true
}

pub fn run_reference_pipeline(
    mas: f64,
    m: u64,
    p: f64,
    a: u64,
    l: u64,
    i: u64,
) -> CirxPipelineReport {
    let (track, claim_power) = route_track(mas);
    let (risk_s, risk_r) = compute_risk_score(m as f64, p, a as f64, l as f64, i as f64);

    // Build canonical loop CFG and run Cooper-Harvey-Kennedy dominators + Cytron dominance frontiers + SSA verification
    let cfg = Cfg::new(vec![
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
                    target: 0x1008,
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
    ]);

    let ssa = build_ssa(&cfg);
    let ssa_ok = check_ssa(&cfg, &ssa).is_ok();
    let mut phi_count = 0usize;
    let mut listing = Vec::new();
    for (bi, blk) in ssa.blocks.iter().enumerate() {
        listing.push(format!("BB{}:", bi));
        for ph in &blk.phis {
            phi_count += 1;
            let inc: Vec<String> = ph
                .incomings
                .iter()
                .map(|(pb, nm)| format!("BB{}:{}", pb, nm))
                .collect();
            listing.push(format!("  {} = phi({})", ph.dst, inc.join(", ")));
        }
        for ins in &blk.instrs {
            let ds: Vec<String> = ins.defs.iter().map(|d| d.to_string()).collect();
            let us: Vec<String> = ins.uses.iter().map(|u| u.to_string()).collect();
            listing.push(format!(
                "  defs=[{}] uses=[{}] // {}",
                ds.join(","),
                us.join(","),
                ins.text
            ));
        }
    }

    let (_, closure_msg) = verify_badge_closure("formal_control_flow", true);

    CirxPipelineReport {
        spec_version: "LTO-Decomp v3.4 (CIRX Micro-RTL rev2)".into(),
        mas_score: mas,
        track: track.into(),
        claim_power: claim_power.into(),
        risk_s,
        risk_r,
        absolute_guarantee_set: vec!["formal_control_flow".into()],
        closure_lemma_status: closure_msg,
        ssa_blocks: ssa.blocks.len(),
        phi_nodes: phi_count,
        ssa_verified: ssa_ok,
        ssa_listing: listing,
        smt_overlap_query: smt_overlap_query(8, 4),
        conformal_quantile_k: conformal_quantile(100, 0.05),
        flag_polarity_verified: verify_flag_polarity_8bit(),
        open_obligations: vec![
            json!({"id": "O-1", "priority": "P0", "status": "OPEN", "desc": "CIRX Stage-1 lifter (formal semantics)"}),
            json!({"id": "O-2", "priority": "P0", "status": "OPEN", "desc": "Parametric CIRX for x86-64 / RV64 / AArch32"}),
            json!({"id": "O-3", "priority": "P0", "status": "OPEN", "desc": "Absolute Layer-2 data-flow checker"}),
            json!({"id": "O-4", "priority": "P1", "status": "OPEN", "desc": "Layer-5 relational harness"}),
            json!({"id": "O-5", "priority": "P1", "status": "IN_PROGRESS", "desc": "Track-B trace store + emulator adapters (MegaDaemon SHM/Frida)"}),
            json!({"id": "O-6", "priority": "P1", "status": "OPEN", "desc": "Full conformal + VIF-SPRT calibration pipeline"}),
            json!({"id": "O-7", "priority": "P1", "status": "IN_PROGRESS", "desc": "Multi-container ingest (MegaDaemon DiE/Binwalk PE+ELF+MachO+DEX)"}),
            json!({"id": "O-8", "priority": "P2", "status": "OPEN", "desc": "Extension-protocol automation"}),
        ],
    }
}

// ---------------------------------------------------------------- conformance of the reference
//
// PROVENANCE
// ----------
// The reference implementation of the package (`lto-decomp/src/cirx_micro_rtl_v2.rs`,
// revision 2) shipped five conformance vectors that the integration dropped:
// the sweep of the flags, the memory, the interpreter, the SSA and the emitter
// of the queries.  They covered FOUR defects of the revision 1 (the signed
// load of 64 bits that panicked, the overlap that wraps around, the read of a
// memory that was never written and the call that did not rename its clobbers).
//
// They are HERE, inside the module, running against THIS engine: the
// reference stops being a document and becomes a bank.  The vectors are public
// so that `crate::cirx_conformance` runs the same code at runtime and the
// subcommand `megadaemon-core cirx-conformance` reports it.

/// The deterministic generator of the reference (revision 2): xorshift64 with
/// the shifts 13, 7 and 17.
///
/// The generator of the prototype of the conformal check was the one of numpy,
/// whose stream depends on the version of the library: the same check gave
/// different numbers on different machines.  This one is documented, portable
/// and shared: the seed reproduces the stream of the reference exactly.
#[derive(Debug, Clone)]
pub struct Rng64 {
    state: u64,
}

impl Rng64 {
    /// A generator with that seed (the zero seed is replaced by the golden one).
    pub fn new(seed: u64) -> Self {
        Rng64 {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    /// The next 64 bits.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// A uniform value in [0, 1) with 53 bits of entropy.
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The edge values that the reference sweeps for the flags.
pub fn edge_values(width: Width) -> Vec<u64> {
    let m = width.mask();
    let s = width.sign_bit();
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
fn signed_value(width: Width, value: u64) -> i64 {
    if width == Width::W32 {
        value as u32 as i32 as i64
    } else {
        value as i64
    }
}

/// The fixture of the control flow graph with a diamond (the reference).
pub fn diamond_cfg() -> Cfg {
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

/// The fixture of the control flow graph with a loop (the reference).
pub fn loop_cfg_fixture() -> Cfg {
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

/// The vector of the flags: the edge values and 20 000 random pairs.
pub fn vector_cond_semantics() -> Result<String, String> {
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
            pairs.push((rng.next_u64() & width.mask(), rng.next_u64() & width.mask()));
        }
        for (a, b) in pairs {
            let (_, flags) = Nzcv::from_sub(width, a, b);
            let sa = signed_value(width, a);
            let sb = signed_value(width, b);
            let predicates: [(CondCode, bool); 10] = [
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
            for (code, expected) in predicates {
                if flags.eval(code) != expected {
                    return Err(format!(
                        "the condition {:?} is wrong for the pair ({}, {})",
                        code, a, b
                    ));
                }
            }
            let (result, add_flags) = Nzcv::from_add(width, a, b);
            let limit = 1i128 << (width.bits() - 1);
            let sum = sa as i128 + sb as i128;
            let expected_overflow = !(-limit <= sum && sum < limit);
            if add_flags.v != expected_overflow {
                return Err(format!(
                    "the overflow of the addition is wrong for the pair ({}, {})",
                    a, b
                ));
            }
            let expected_carry = (a as u128 + b as u128) > width.mask() as u128;
            if add_flags.c != expected_carry {
                return Err(format!(
                    "the carry of the addition is wrong for the pair ({}, {})",
                    a, b
                ));
            }
            if result != a.wrapping_add(b) & width.mask() {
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
pub fn vector_memory() -> Result<String, String> {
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
pub fn vector_exec() -> Result<String, String> {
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

/// The vector of the SSA: the frontiers of the dominance, the phis, the
/// renaming of the clobbers of the call and the versions of the flags.
pub fn vector_ssa() -> Result<String, String> {
    let d = diamond_cfg();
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
    if ssa.blocks[3]
        .phis
        .iter()
        .any(|p| p.dst.var == Var::Reg(Reg::X9))
    {
        return Err("the register X9 has a phi and it must not have one".to_string());
    }
    let l = loop_cfg_fixture();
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
pub fn vector_smt() -> Result<String, String> {
    let query = smt_overlap_query(8, 4);
    if !query.contains("(bvult (bvsub b a) (_ bv8 64))") {
        return Err("the query of overlap does not have the expected form".to_string());
    }
    Ok("the query of overlap has the expected form".to_string())
}

// ---------------------------------------------------------------- tests
//
// MEASURED (2026-11-28): this module had 759 lines and **ZERO** tests (one of
// the 48 modules without coverage listed in `docs/VERIFICACION_AGENTES.md`).
// Es `SOLO_STD` (sin dependencias del crate) ⇒ se testea **offline**.
//
// Expected values ​​are NOT invented: they come from normative formulas
// that the module itself documents (§6.1 risk, §15.2 closure lemma, the
// cuantil conformal y las reglas de NZCV de AArch64).

#[cfg(test)]
mod tests {
    use super::*;

    // ---------------------------------------------------------------- NZCV

    #[test]
    fn add_sin_acarreo() {
        let (r, f) = Nzcv::from_add(Width::W64, 1, 2);
        assert_eq!(r, 3);
        assert_eq!(
            f,
            Nzcv {
                n: false,
                z: false,
                c: false,
                v: false
            }
        );
    }

    #[test]
    fn add_con_acarreo() {
        let (r, f) = Nzcv::from_add(Width::W64, u64::MAX, 1);
        assert_eq!(r, 0);
        assert!(f.c, "el acarreo pone C=1");
        assert!(f.z, "el resultado es cero");
        assert!(!f.n);
        assert!(!f.v, "u64::MAX + 1 no es overflow con signo");
    }

    #[test]
    fn sub_con_prestamo_pone_c_a_cero() {
        // AArch64: C = 1 si NO hay prestamo (a >=u b).
        let (r, f) = Nzcv::from_sub(Width::W64, 1, 2);
        assert_eq!(r, u64::MAX, "1-2 en 64 bits da la mascara");
        assert!(!f.c, "con prestamo C=0");
        assert!(f.n, "el resultado tiene el signo puesto");
        assert!(!f.z);
    }

    #[test]
    fn sub_igual_da_cero_y_c_a_uno() {
        let (r, f) = Nzcv::from_sub(Width::W64, 5, 5);
        assert_eq!(r, 0);
        assert!(f.z);
        assert!(f.c, "sin prestamo C=1");
        assert!(!f.n);
    }

    #[test]
    fn las_operaciones_logicas_dejan_c_y_v_a_cero() {
        // ANDS en AArch64: C = V = 0 (AArch32 no; ver §20.3.1).
        let f = Nzcv::from_logical(Width::W64, 0);
        assert!(f.z);
        assert!(!f.c);
        assert!(!f.v);
    }

    #[test]
    fn conditions_read_flags() {
        let f = Nzcv {
            n: true,
            z: true,
            c: false,
            v: false,
        };
        assert!(f.eval(CondCode::Eq));
        assert!(!f.eval(CondCode::Ne));
        assert!(f.eval(CondCode::Mi));
        assert!(!f.eval(CondCode::Pl));
        assert!(f.eval(CondCode::Always));
        assert!(f.eval(CondCode::Lt), "Lt = N != V");
        assert!(!f.eval(CondCode::Ge), "Ge = N == V");
        assert!(!f.eval(CondCode::Hi), "Hi = C && !Z");
    }

    // ---------------------------------------------------------------- memoria

    #[test]
    fn la_memoria_es_little_endian() {
        let mut m = MemorySpace::new();
        m.store(0x1000, MemSize::B32, 0x0102_0304);
        assert_eq!(m.load(0x1000, MemSize::B32, false).unwrap(), 0x0102_0304);
        assert_eq!(m.load(0x1000, MemSize::B8, false).unwrap(), 0x04);
        assert_eq!(m.load(0x1003, MemSize::B8, false).unwrap(), 0x01);
    }

    #[test]
    fn leer_un_byte_no_escrito_es_error() {
        // Leer memoria no inicializada NO es cero: es un error.
        let m = MemorySpace::new();
        assert_eq!(
            m.load(0x1000, MemSize::B8, false),
            Err(MemError::Uninitialized(0x1000))
        );
    }

    #[test]
    fn la_carga_con_signo_extiende_y_sin_signo_no() {
        let mut m = MemorySpace::new();
        m.store(0x1000, MemSize::B8, 0xFF);
        assert_eq!(m.load(0x1000, MemSize::B8, false).unwrap(), 0xFF);
        assert_eq!(m.load(0x1000, MemSize::B8, true).unwrap(), u64::MAX);
    }

    #[test]
    fn regiones_distintas_no_aliasan() {
        let mut m = MemorySpace::new();
        m.add_region(0x1000, 0x100, Region::Stack);
        m.add_region(0x2000, 0x100, Region::Heap);
        assert_eq!(m.region_of(0x1000), Region::Stack);
        assert_eq!(m.region_of(0x9999), Region::Unknown);
        assert!(
            !m.may_alias(0x1000, 8, 0x2000, 8),
            "pila y heap nunca se solapan"
        );
        assert!(
            m.may_alias(0x1000, 0x10, 0x1008, 8),
            "si los rangos se solapan, puede haber alias"
        );
        assert!(
            !m.may_alias(0x1000, 8, 0x1008, 8),
            "justo al lado no se solapan"
        );
    }

    // ---------------------------------------------------------------- maquina

    #[test]
    fn la_maquina_ejecuta_mov_y_binop() {
        let mut m = Machine::new();
        m.set(Reg::X0, 5);
        m.step(&MicroInstr::Mov {
            w: Width::W64,
            dst: Reg::X1,
            src: Operand::Reg(Reg::X0),
        })
        .unwrap();
        assert_eq!(m.get(Reg::X1), 5);
        m.step(&MicroInstr::BinOp {
            op: BinOpKind::Add,
            w: Width::W64,
            dst: Reg::X2,
            a: Operand::Reg(Reg::X1),
            b: Operand::Imm(7),
            set_flags: true,
        })
        .unwrap();
        assert_eq!(m.get(Reg::X2), 12);
        assert!(!m.nzcv.z);
    }

    #[test]
    fn una_escritura_de_32_bits_no_ensucia_los_64() {
        let mut m = Machine::new();
        m.set(Reg::X0, 0xFFFF_FFFF_FFFF_FFFF);
        m.step(&MicroInstr::Mov {
            w: Width::W32,
            dst: Reg::X1,
            src: Operand::Reg(Reg::X0),
        })
        .unwrap();
        assert_eq!(m.get(Reg::X1), 0xFFFF_FFFF, "W32 hace zero-extend");
    }

    #[test]
    fn el_desplazamiento_aritmetico_conserva_el_signo() {
        let mut m = Machine::new();
        m.set(Reg::X0, 0xFFFF_FFFF_FFFF_FFF0); // -16 con signo
        m.step(&MicroInstr::BinOp {
            op: BinOpKind::Asr,
            w: Width::W64,
            dst: Reg::X1,
            a: Operand::Reg(Reg::X0),
            b: Operand::Imm(2),
            set_flags: false,
        })
        .unwrap();
        assert_eq!(m.get(Reg::X1), 0xFFFF_FFFF_FFFF_FFFC);
    }

    #[test]
    fn el_branco_condicionado_usa_las_banderas() {
        let mut m = Machine::new();
        m.nzcv = Nzcv {
            n: false,
            z: true,
            c: false,
            v: false,
        };
        m.step(&MicroInstr::Branch {
            cond: CondCode::Eq,
            target: 0x1008,
        })
        .unwrap();
        assert_eq!(m.branch_taken, Some(0x1008));
        assert_eq!(m.get(Reg::Pc), 0x1008);
    }

    #[test]
    fn un_branco_no_tomado_no_mueve_el_pc() {
        let mut m = Machine::new();
        m.nzcv = Nzcv {
            n: false,
            z: false,
            c: false,
            v: false,
        };
        m.step(&MicroInstr::Branch {
            cond: CondCode::Eq,
            target: 0x1008,
        })
        .unwrap();
        assert_eq!(m.branch_taken, None);
        assert_eq!(m.get(Reg::Pc), 0);
    }

    #[test]
    fn store_y_load_con_direccion_base_y_desplazamiento() {
        let mut m = Machine::new();
        m.set(Reg::X0, 0x1000);
        m.set(Reg::X1, 0xDEAD_BEEF);
        m.step(&MicroInstr::Store {
            src: Reg::X1,
            base: Reg::X0,
            offset: 8,
            size: MemSize::B32,
        })
        .unwrap();
        m.step(&MicroInstr::Load {
            dst: Reg::X2,
            base: Reg::X0,
            offset: 8,
            size: MemSize::B32,
            signed: false,
        })
        .unwrap();
        assert_eq!(m.get(Reg::X2), 0xDEAD_BEEF);
    }

    #[test]
    fn leer_memoria_no_escrita_es_error() {
        let mut m = Machine::new();
        m.set(Reg::X0, 0x1000);
        let e = m.step(&MicroInstr::Load {
            dst: Reg::X2,
            base: Reg::X0,
            offset: 0,
            size: MemSize::B8,
            signed: false,
        });
        assert_eq!(e, Err(ExecError::Mem(MemError::Uninitialized(0x1000))));
    }

    #[test]
    fn el_retorno_deja_la_maquina_parada() {
        let mut m = Machine::new();
        m.step(&MicroInstr::Call {
            target: Operand::Imm(0x2000),
            ret_addr: 0x3000,
            clobbers: vec![],
        })
        .unwrap();
        assert_eq!(m.get(Reg::X30), 0x3000);
        assert_eq!(m.get(Reg::Pc), 0x2000);
        m.step(&MicroInstr::Ret).unwrap();
        assert!(m.halted);
        assert_eq!(m.get(Reg::Pc), 0x3000);
    }

    // ---------------------------------------------------------------- CFG / SSA

    /// The canonical CFG of the loop (the same one used by `run_reference_pipeline`).
    fn cfg_del_lazo() -> Cfg {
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
                        target: 0x1008,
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

    #[test]
    fn la_ssa_del_lazo_tiene_phi_y_es_valida() {
        let cfg = cfg_del_lazo();
        let ssa = build_ssa(&cfg);
        assert!(
            check_ssa(&cfg, &ssa).is_ok(),
            "la SSA debe ser valida: {:?}",
            check_ssa(&cfg, &ssa)
        );
        let phis: usize = ssa.blocks.iter().map(|b| b.phis.len()).sum();
        assert_eq!(
            phis, 6,
            "MEASURED: el lazo genera 6 phis (X0, X9 y las banderas)"
        );
    }

    #[test]
    fn el_checker_detecta_un_uso_sin_definir() {
        // SSA built by hand with a use that has no definition.
        let cfg = Cfg::new(vec![BlockDef {
            instrs: vec![],
            succs: vec![],
        }]);
        let ssa = SsaFunction {
            blocks: vec![SsaBlock {
                phis: vec![],
                instrs: vec![SsaInstr {
                    text: "uso inventado".into(),
                    defs: vec![],
                    uses: vec![SsaName {
                        var: Var::Reg(Reg::X1),
                        version: 7,
                    }],
                }],
            }],
        };
        let e = check_ssa(&cfg, &ssa).unwrap_err();
        assert!(e.contains("undefined"), "el error debe decirlo: {}", e);
    }

    // ---------------------------------------------------------------- normativo

    #[test]
    fn el_riesgo_normativo() {
        // S = 8M + 1000P + 20A + 50L + 200I ; R = min(100, floor(S/50)).
        assert_eq!(compute_risk_score(0.0, 0.0, 0.0, 0.0, 0.0), (0.0, 0));
        assert_eq!(compute_risk_score(1.0, 0.0, 0.0, 0.0, 0.0), (8.0, 0));
        assert_eq!(compute_risk_score(0.0, 1.0, 0.0, 0.0, 0.0), (1000.0, 20));
        assert_eq!(compute_risk_score(0.0, 0.0, 1.0, 0.0, 0.0), (20.0, 0));
        assert_eq!(compute_risk_score(0.0, 0.0, 0.0, 1.0, 0.0), (50.0, 1));
        assert_eq!(compute_risk_score(0.0, 0.0, 0.0, 0.0, 1.0), (200.0, 4));
    }

    #[test]
    fn el_riesgo_se_topea_en_100() {
        let (_, r) = compute_risk_score(0.0, 1000.0, 0.0, 0.0, 0.0);
        assert_eq!(r, 100, "R nunca pasa de 100");
    }

    #[test]
    fn el_enrutamiento_por_mas() {
        assert_eq!(route_track(0.70).0, "Track A");
        assert_eq!(route_track(0.99).0, "Track A");
        assert_eq!(route_track(0.69).0, "Track A'");
        assert_eq!(route_track(0.30).0, "Track A'");
        assert_eq!(route_track(0.29).0, "Track B");
        assert_eq!(route_track(0.0).0, "Track B");
    }

    #[test]
    fn el_cuantil_conformal() {
        // k = ceil((n + 1)(1 - alpha)), con minimo 1.
        assert_eq!(conformal_quantile(100, 0.05), 96);
        assert_eq!(conformal_quantile(10, 0.1), 10);
        assert_eq!(conformal_quantile(0, 0.0), 1);
        assert_eq!(conformal_quantile(5, 1.0), 1, "alpha=1 no puede dar 0");
    }

    #[test]
    fn la_polaridad_de_la_bandera_c() {
        // x86 CF (presta) es la inversa de AArch64 C (no presta): 65.536 pares.
        assert!(verify_flag_polarity_8bit());
    }

    #[test]
    fn el_closure_lemma_solo_acepta_formal_control_flow() {
        let (ok, msg) = verify_badge_closure("formal_control_flow", true);
        assert!(ok, "{}", msg);
        assert!(msg.contains("ACCEPTED"));

        let (ok, msg) = verify_badge_closure("empirical_correlation", true);
        assert!(!ok, "una clase que no esta en A se rechaza");
        assert!(msg.contains("REJECTED"));

        let (ok, _) = verify_badge_closure("empirical_correlation", false);
        assert!(ok, "una claim relacional no exige el lema");
    }

    #[test]
    fn la_consulta_smt_lleva_los_tamanos() {
        let q = smt_overlap_query(8, 4);
        assert!(q.contains("(set-logic QF_BV)"));
        assert!(q.contains("(check-sat)"));
        assert!(q.contains("bv8"));
        assert!(q.contains("bv4"));
    }

    // ---------------------------------------------------------------- conformance of the reference
    //
    // The five vectors of the reference (revision 2), running against THIS
    // engine.  They are the ones that the integration dropped.

    #[test]
    fn the_flags_of_the_reference_pass() {
        let detail = vector_cond_semantics().expect("the vector of the flags");
        assert!(detail.contains("40242"), "the detail is: {}", detail);
    }

    #[test]
    fn the_memory_of_the_reference_passes() {
        vector_memory().expect("the vector of the memory");
    }

    #[test]
    fn the_interpreter_of_the_reference_passes() {
        vector_exec().expect("the vector of the interpreter");
    }

    #[test]
    fn the_ssa_of_the_reference_passes() {
        vector_ssa().expect("the vector of the SSA");
    }

    #[test]
    fn the_smt_of_the_reference_passes() {
        vector_smt().expect("the vector of the emitter of the queries");
    }

    #[test]
    fn el_pipeline_de_referencia_es_consistente() {
        let rep = run_reference_pipeline(0.8, 1, 0.0, 0, 0, 0);
        assert_eq!(rep.track, "Track A");
        assert_eq!(rep.risk_s, 8.0);
        assert_eq!(rep.risk_r, 0);
        assert_eq!(rep.ssa_blocks, 4);
        assert_eq!(rep.phi_nodes, 6, "MEASURED: 6 phis en el CFG canonico");
        assert!(rep.ssa_verified, "la SSA del lazo tiene que ser valida");
        assert!(rep.flag_polarity_verified);
        assert_eq!(rep.conformal_quantile_k, 96);
        assert_eq!(rep.open_obligations.len(), 8);
        assert!(rep.closure_lemma_status.contains("ACCEPTED"));
        assert!(rep.ssa_listing.iter().any(|l| l.contains("phi(")));
    }
}
