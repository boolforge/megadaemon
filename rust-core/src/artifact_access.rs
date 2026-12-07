// ! MegaDaemon v13.4 — Access to artifacts: how two policies are combined.
//!
// ! WHAT IT SOLVES
//!
// ! The daemon grants permissions per artifact (read, change, create, delete)
// ! and those permissions arrive from several places at once: the capability
//! class of the tool (`tool_policy.rs`), the scope of the agent, the
// ! concrete permission the user asked for and the global ceiling of the
// ! environment. The classic risk is that **composing them produces a
// ! permission that none of them had**.
//!
// ! This module makes that impossible, with two rules:
//!
// !   * **Combining can only reduce.** The intersection of two accesses is
// !     access bit by bit: a permission that is missing in one of the two is
// !     missing in the result. There is no way for the composition to widen.
// !   * **The ceiling wins.** If the environment only admits a set of verbs,
// !     a right that this ceiling does not contain is removed **even if** the
// !     scope authorized it: the narrowest one wins, and widening is
//!     impossible.
//!
// ! And a default with judgment: attaching an artifact as context grants
// ! **read and nothing else**; the rest has to be asked for.
//!
// ! WHY IT MATTERS IN MEGADAEMON
//!
//! `tool_policy.rs` decides whether a tool may touch something. With this
// ! module, the decision is composed with a rule that does not depend on who
//! is calling: the result of `intersect` is always the narrowest of all.
// ! That turns "it cannot be widened" into a property of the code and not
// ! into a promise.
//!
//! ORIGIN
//!
//! Transplanted from `miuuyy/Octopus-SI-OS`
//! (`crates/octopus-policy/src/lib.rs`, MIT), specifically `ArtifactVerb`,
//! `ArtifactAccess` (`read_only`, `none`, `full`, `allows`,
//! `grants_any`, `intersect`, `masked_by_verbs`) and `CapSet`
//! (`intersect`, `without`, `is_subset`). The names are adapted to the
// ! English of the daemon and the part of the upstream that ties the policy
// ! to its own declaration format is left out.

use std::collections::BTreeSet;

// / A verb over an artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verb {
    // / Read the content.
    Read,
    /// Modify an existing artifact.
    Change,
    // /Create a new artifact.
    Create,
    /// Delete an artifact.
    Delete,
}

impl Verb {
    // / All the verbs, from the mildest to the most destructive.
    pub const ALL: [Verb; 4] = [Self::Read, Self::Change, Self::Create, Self::Delete];

    // / The name of the verb, as it is written in the traces and in the
    /// journal.
    # [must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Change => "change",
            Self::Create => "create",
            Self::Delete => "delete",
        }
    }
}

// / A set of verbs.
///
// / It is used for the ceiling of the environment (which verbs are admitted)
// / and for the forbidden verbs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerbSet(BTreeSet<Verb>);

impl VerbSet {
    // / The empty set (it admits nothing).
    # [must_use]
    pub fn empty() -> Self {
        Self(BTreeSet::new())
    }

    // / The set of the given verbs.
    # [must_use]
    pub fn of<I: IntoIterator<Item = Verb>>(verbs: I) -> Self {
        Self(verbs.into_iter().collect())
    }

    // / The four verbs.
    # [must_use]
    pub fn all() -> Self {
        Self::of(Verb::ALL)
    }

    // / Intersection with another set: only the common verbs are left.
    # [must_use]
    pub fn intersection(&self, other: &Self) -> Self {
        Self(self.0.intersection(&other.0).copied().collect())
    }

    // / The set without the given verbs.
    # [must_use]
    pub fn without<I: IntoIterator<Item = Verb>>(&self, forbidden: I) -> Self {
        let forbidden: BTreeSet<Verb> = forbidden.into_iter().collect();
        Self(
            self.0
                .iter()
                .copied()
                .filter(|v| !forbidden.contains(v))
                .collect(),
        )
    }

    // / Whether the set contains the verb.
    # [must_use]
    pub fn contains(&self, verb: Verb) -> bool {
        self.0.contains(&verb)
    }

    // / Whether the set is a subset of another one.
    # [must_use]
    pub fn is_subset(&self, other: &Self) -> bool {
        self.0.is_subset(&other.0)
    }

    // / How many verbs it has.
    # [must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    // / Whether the set is empty.
    # [must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

// / The rights over an artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArtifactAccess {
    /// Read.
    pub read: bool,
    /// Modify.
    pub change: bool,
    /// Create.
    pub create: bool,
    /// Delete.
    pub delete: bool,
}

impl Default for ArtifactAccess {
    fn default() -> Self {
        Self::read_only()
    }
}

impl ArtifactAccess {
    // / Attaching an artifact as context grants **read and nothing else**: it
    // / is the default, and the rest has to be asked for.
    # [must_use]
    pub const fn read_only() -> Self {
        Self {
            read: true,
            change: false,
            create: false,
            delete: false,
        }
    }

    // / Not right at all.
    # [must_use]
    pub const fn none() -> Self {
        Self {
            read: false,
            change: false,
            create: false,
            delete: false,
        }
    }

    // / All the rights.
    # [must_use]
    pub const fn full() -> Self {
        Self {
            read: true,
            change: true,
            create: true,
            delete: true,
        }
    }

    // / Whether this access grants the verb.
    # [must_use]
    pub const fn allows(&self, verb: Verb) -> bool {
        match verb {
            Verb::Read => self.read,
            Verb::Change => self.change,
            Verb::Create => self.create,
            Verb::Delete => self.delete,
        }
    }

    // / Whether it grants any right.
    # [must_use]
    pub const fn grants_any(&self) -> bool {
        self.read || self.change || self.create || self.delete
    }

    // / The intersection with another access.
    ///
    // / Combining **can only reduce**: a right that is missing in either of
    // / the two is missing in the result. The intersection is commutative,
    // / idempotent and never wider than its two inputs.
    # [must_use]
    pub const fn intersect(&self, other: &Self) -> Self {
        Self {
            read: self.read && other.read,
            change: self.change && other.change,
            create: self.create && other.create,
            delete: self.delete && other.delete,
        }
    }

    // / The rights masked by a ceiling of verbs.
    ///
    // / A right that the ceiling does not admit is removed **even if** this
    // / access had it: the narrowest ceiling wins and widening is impossible.
    # [must_use]
    pub fn masked_by(&self, ceiling: &VerbSet) -> Self {
        Self {
            read: self.read && ceiling.contains(Verb::Read),
            change: self.change && ceiling.contains(Verb::Change),
            create: self.create && ceiling.contains(Verb::Create),
            delete: self.delete && ceiling.contains(Verb::Delete),
        }
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn the_default_is_read_only() {
        let access = ArtifactAccess::default();
        assert!(access.allows(Verb::Read));
        assert!(!access.allows(Verb::Change));
        assert!(!access.allows(Verb::Create));
        assert!(!access.allows(Verb::Delete));
    }

    # [test]
    fn none_grants_nothing_and_full_grants_everything() {
        assert!(!ArtifactAccess::none().grants_any());
        assert!(ArtifactAccess::full().grants_any());
        for verb in Verb::ALL {
            assert!(ArtifactAccess::full().allows(verb));
        }
    }

    # [test]
    fn the_intersection_never_widens() {
        let a = ArtifactAccess::full();
        let b = ArtifactAccess::read_only();
        let i = a.intersect(&b);
        assert!(i.allows(Verb::Read));
        assert!(!i.allows(Verb::Change));
        assert!(!i.allows(Verb::Create));
        assert!(!i.allows(Verb::Delete));
    }

    # [test]
    fn the_intersection_is_commutative_and_idempotent() {
        let a = ArtifactAccess {
            read: true,
            change: true,
            create: false,
            delete: true,
        };
        let b = ArtifactAccess {
            read: true,
            change: false,
            create: false,
            delete: false,
        };
        assert_eq!(a.intersect(&b), b.intersect(&a));
        assert_eq!(a.intersect(&a), a);
    }

    # [test]
    fn the_intersection_is_narrower_than_each_input() {
        let a = ArtifactAccess::full();
        let b = ArtifactAccess {
            read: true,
            change: false,
            create: true,
            delete: false,
        };
        let i = a.intersect(&b);
        for verb in Verb::ALL {
            assert!(!i.allows(verb) || (a.allows(verb) && b.allows(verb)));
        }
    }

    # [test]
    fn the_ceiling_wins_over_an_authorized_right() {
        let access = ArtifactAccess::full();
        let ceiling = VerbSet::of([Verb::Read]);
        let limited = access.masked_by(&ceiling);
        assert!(limited.allows(Verb::Read));
        assert!(!limited.allows(Verb::Change));
        assert!(!limited.allows(Verb::Create));
        assert!(!limited.allows(Verb::Delete));
    }

    # [test]
    fn an_empty_ceiling_lets_nothing_through() {
        let limited = ArtifactAccess::full().masked_by(&VerbSet::empty());
        assert!(!limited.grants_any());
    }

    # [test]
    fn the_ceiling_never_widens() {
        let access = ArtifactAccess::read_only();
        let ceiling = VerbSet::all();
        assert_eq!(access.masked_by(&ceiling), access);
    }

    # [test]
    fn the_set_intersects_subtracts_and_compares() {
        let a = VerbSet::of([Verb::Read, Verb::Change]);
        let b = VerbSet::of([Verb::Change, Verb::Delete]);
        let i = a.intersection(&b);
        assert_eq!(i.len(), 1);
        assert!(i.contains(Verb::Change));
        assert!(!i.contains(Verb::Read));
        let without = a.without([Verb::Change]);
        assert!(without.contains(Verb::Read));
        assert!(!without.contains(Verb::Change));
        assert!(without.is_subset(&a));
        assert!(!a.is_subset(&without));
    }

    # [test]
    fn the_verbs_have_a_stable_name() {
        assert_eq!(Verb::Read.name(), "read");
        assert_eq!(Verb::Change.name(), "change");
        assert_eq!(Verb::Create.name(), "create");
        assert_eq!(Verb::Delete.name(), "delete");
    }
}
