//! The 7 variants of the `oneof` `failure_details` of `AuthResult`.
//!
//! ITAB VERIFICATION
//! ---------------------
//! Each variant is a concrete implementation of the interface
//! `failure_details`, and each one has its **itab** (method table) at a
//! different VA in the binary:
//!
//! | Variant | Itab | Does the LS build it? |
//! |-------------------------|-------------|-----------------------|
//! | `ineligible`            | `0x8f12448` | yes — `ValidateAndOnboardAccount` (0x70e63bc) |
//! | `verification_required` | `0x8f12468` | yes — `buildErrorResp` (0x70e5874) |
//! | `tos_violation`         | `0x8f12488` | yes — `buildErrorResp` (0x70e5920) |
//! | `general_error`         | `0x8f124a8` | yes — `buildErrorResp` (0x70e5490) |
//! | `project_required`      | `0x8f124c8` | yes — `(*EnterpriseAuthValidator).Validate` (0x70e5cd4) |
//! | `headless_auth_required`| `0x8f124e8` | **NEVER** (if it arrives, it came from the server) |
//! | `license_required`      | `0x8f12508` | yes — `(*EnterpriseAuthValidator).Validate` (0x70e5e4c) |
//!
//! Reading of each variant: *type-switch* at 0x70e19ec, 0x70e1ac0, and
//! 0x70e2200 (error branch of `validateCurrentAuth`) and at 0x70e63bc (onboarding
//! branch).
//!
//! `validateCurrentAuth` does **not** select a variant: the error is built by
//! `buildErrorResp`, and `Ineligible`/`ProjectRequired`/`LicenseRequired` are
//! set by onboarding and the enterprise validator.

use serde::{Deserialize, Serialize};

/// Discriminant of the `oneof` `failure_details`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// `ineligible`: the user's tier does not entitle the service.
    Ineligible,
    /// `verification_required`: identity verification is missing.
    VerificationRequired,
    /// `tos_violation`: terms of service violation.
    TosViolation,
    /// `general_error`: generic error, with a free-form `reason`.
    GeneralError,
    /// `project_required`: a project must be selected or created.
    ProjectRequired,
    /// `headless_auth_required`: Browser authentication is required.
    HeadlessAuthRequired,
    /// `license_required`: license is missing.
    LicenseRequired,
}

impl FailureKind {
    /// Name of the variant as named by the proto.
    pub fn as_str(self) -> &'static str {
        match self {
            FailureKind::Ineligible => "ineligible",
            FailureKind::VerificationRequired => "verification_required",
            FailureKind::TosViolation => "tos_violation",
            FailureKind::GeneralError => "general_error",
            FailureKind::ProjectRequired => "project_required",
            FailureKind::HeadlessAuthRequired => "headless_auth_required",
            FailureKind::LicenseRequired => "license_required",
        }
    }
}

/// Catalog of a variant: discriminant + itab + where it is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FailureVariant {
    /// Logical discriminant.
    pub kind: FailureKind,
    /// Actual VA of the itab of the concrete implementation.
    pub itab: u64,
    /// Name of the concrete type in Google Go.
    pub concrete_type: &'static str,
    /// `true` if the LS **never** builds this variant.
    pub never_built: bool,
}

/// The 7 verified variants, in itab order.
pub const FAILURE_VARIANTS: [FailureVariant; 7] = [
    FailureVariant {
        kind: FailureKind::Ineligible,
        itab: 0x8f12448,
        concrete_type: "exa.language_server_pb.IneligibleInfo",
        never_built: false,
    },
    FailureVariant {
        kind: FailureKind::VerificationRequired,
        itab: 0x8f12468,
        concrete_type: "exa.language_server_pb.VerificationRequiredInfo",
        never_built: false,
    },
    FailureVariant {
        kind: FailureKind::TosViolation,
        itab: 0x8f12488,
        concrete_type: "exa.language_server_pb.TosViolationInfo",
        never_built: false,
    },
    FailureVariant {
        kind: FailureKind::GeneralError,
        itab: 0x8f124a8,
        concrete_type: "exa.language_server_pb.GeneralErrorInfo",
        never_built: false,
    },
    FailureVariant {
        kind: FailureKind::ProjectRequired,
        itab: 0x8f124c8,
        concrete_type: "exa.language_server_pb.ProjectRequiredInfo",
        never_built: false,
    },
    FailureVariant {
        kind: FailureKind::HeadlessAuthRequired,
        itab: 0x8f124e8,
        concrete_type: "exa.language_server_pb.HeadlessAuthRequiredInfo",
        never_built: true,
    },
    FailureVariant {
        kind: FailureKind::LicenseRequired,
        itab: 0x8f12508,
        concrete_type: "exa.language_server_pb.LicenseRequiredInfo",
        never_built: false,
    },
];

/// Contents of the `oneof` `failure_details`.
///
/// Modeled as a flat enum (instead of a `dyn Trait`) so that it is
/// `Serialize`, comparable, and easy to map to other languages: the end
/// goal is for MegaDaemon to communicate this via JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FailureDetails {
    /// The user's tier does not give the right to the service.
    Ineligible,
    /// Identity verification is missing.
    VerificationRequired,
    /// Terms of service violation.
    TosViolation,
    /// Generic error with a free-form `reason` (field 1 of the message).
    GeneralError {
        /// Human-readable reason.
        reason: String,
    },
    /// A project must be selected or created.
    ///
    /// No fields ⇒ the reason goes in `ui_message` or in the `reason` of a
    /// `general_error`. (UNVERIFIED: the exact text set by the LS.)
    ProjectRequired,
    /// Browser authentication is required; `auth_url` is the URL.
    HeadlessAuthRequired {
        /// URL to which the user should go.
        auth_url: String,
    },
    /// License is missing.
    ///
    /// No fields ⇒ the reason goes in `ui_message` or in `general_error.reason`.
    LicenseRequired,
}

impl FailureDetails {
    /// Discriminant of the variant.
    pub fn kind(&self) -> FailureKind {
        match self {
            FailureDetails::Ineligible => FailureKind::Ineligible,
            FailureDetails::VerificationRequired => FailureKind::VerificationRequired,
            FailureDetails::TosViolation => FailureKind::TosViolation,
            FailureDetails::GeneralError { .. } => FailureKind::GeneralError,
            FailureDetails::ProjectRequired => FailureKind::ProjectRequired,
            FailureDetails::HeadlessAuthRequired { .. } => FailureKind::HeadlessAuthRequired,
            FailureDetails::LicenseRequired => FailureKind::LicenseRequired,
        }
    }

    /// Readable reason for the variant, or empty string if it does not have one.
    ///
    /// It is the equivalent of the generated getters (`GetReason`, `GetAuthURL`).
    pub fn reason(&self) -> &str {
        match self {
            FailureDetails::GeneralError { reason } => reason.as_str(),
            FailureDetails::HeadlessAuthRequired { auth_url } => auth_url.as_str(),
            _ => "",
        }
    }

    /// Returns the catalog (itab included) of this variant.
    pub fn variant(&self) -> Option<&'static FailureVariant> {
        FAILURE_VARIANTS.iter().find(|v| v.kind == self.kind())
    }
}

/// Generic error with reason.
pub fn general_error(reason: impl Into<String>) -> FailureDetails {
    FailureDetails::GeneralError {
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn there_are_exactly_seven_variants() {
        assert_eq!(FAILURE_VARIANTS.len(), 7);
    }

    #[test]
    fn itabs_are_unique_and_known() {
        let mut seen = HashSet::new();
        for v in &FAILURE_VARIANTS {
            assert!(seen.insert(v.itab), "itab duplicado: 0x{:x}", v.itab);
            assert_ne!(v.itab, 0);
        }
        // The itabs are contiguous: 0x8f12448 .. 0x8f12508, step 0x20.
        let mut sorted: Vec<u64> = FAILURE_VARIANTS.iter().map(|v| v.itab).collect();
        sorted.sort_unstable();
        assert_eq!(sorted[0], 0x8f12448);
        assert_eq!(sorted[6], 0x8f12508);
        for w in sorted.windows(2) {
            assert_eq!(w[1] - w[0], 0x20);
        }
    }

    #[test]
    fn headless_auth_required_is_never_built_by_the_ls() {
        let v = FAILURE_VARIANTS
            .iter()
            .find(|v| v.kind == FailureKind::HeadlessAuthRequired)
            .expect("la variante existe");
        assert!(v.never_built);
    }

    #[test]
    fn kind_and_reason_are_consistent() {
        let e = general_error("boom");
        assert_eq!(e.kind(), FailureKind::GeneralError);
        assert_eq!(e.reason(), "boom");
        assert_eq!(e.variant().map(|v| v.itab), Some(0x8f124a8));

        let p = FailureDetails::ProjectRequired;
        assert_eq!(p.reason(), "");
        assert_eq!(p.variant().map(|v| v.itab), Some(0x8f124c8));
    }

    #[test]
    fn serializes_with_a_kind_tag() {
        let js = serde_json::to_string(&general_error("x")).expect("serializa");
        assert!(js.contains("general_error"), "json inesperado: {js}");
        assert!(js.contains("\"x\""), "json inesperado: {js}");
    }
}
