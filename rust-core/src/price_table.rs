//! F3 - **the single price table of the whole fleet**.
//!
//! WHY THIS FILE IS THE ONLY ONE:
//!
//! Until 2026-12-03 the repo carried **two** lists of model prices:
//! `price_table::FLEET_PRICES` (37 models, with source + capture date) and
//! `delegate::PRICING_TABLE` (49 models, with provider), plus two more
//! copies of the same knowledge in `delegate::PRICING_SOURCES` and
//! `delegate::PRICING_OVERRIDES`.  They disagreed on six models, and the
//! duplication meant a price could be changed in one list and not the other
//! (the spend ledger and the delegation engine then priced the same model
//! differently).  Now this table is the **only** list: the delegation
//! engine, the spend ledger and the cockpit all read it.
//!
//! THE RULE (unchanged): **no figure is invented**.  Every row keeps the
//! official URL and the date it was read; what cannot be cited does not
//! enter the table, so the `PriceBook` reports it as *unknown* and the
//! router penalises it (`NO VERIFICADO`), never `0`.
//!
//! UNITS: providers publish **USD per 1M tokens**; the `PriceBook` works
//! **per 1K**, so the conversion is /1000 (the classic bug: confusing 1M
//! with 1K means 1000x too much).
//!
//! MERGE RULE (2026-12-03): where the two old lists disagreed, the
//! **higher** price wins, so a budget estimate is never optimistic; the row
//! note says which two figures were in conflict.
//!
//! Source of the table: [`docs/F3_PRECIOS.md`](../../docs/F3_PRECIOS.md).

use crate::agent_loop::{Cost, PriceBook};
use serde_json::{json, Value};

/// Date of the newest capture of this table.
pub const CAPTURED_AT: &str = "2026-11-20";

/// Date of the previous capture (the rows merged in from the delegation table).
pub const CAPTURED_AT_PREV: &str = "2026-11-19";

/// Official source of OpenAI (rates per 1M tokens).
pub const SRC_OPENAI: &str = "https://platform.openai.com/docs/pricing";
/// Official source of Anthropic (rates per MTok).
pub const SRC_ANTHROPIC: &str = "https://docs.anthropic.com/en/docs/about-claude/pricing";
/// Official source of Google AI Studio (rates per 1M tokens).
pub const SRC_GOOGLE: &str = "https://aistudio.google.com/docs/pricing";
/// Official source of MiniMax (rates per 1M tokens).
pub const SRC_MINIMAX: &str = "https://platform.minimax.io/docs/pricing/overview";
/// Official source of DeepSeek (rates per 1M tokens).
pub const SRC_DEEPSEEK: &str = "https://api-docs.deepseek.com/quick_start/pricing";
/// Official source of Moonshot / Kimi (the provider publishes in CNY).
pub const SRC_MOONSHOT: &str = "https://platform.kimi.ai/docs/pricing";

/// A row of the table, exactly as the provider publishes it.
#[derive(Clone, Debug)]
pub struct FleetPrice {
    /// Canonical model name (dots for versions: `claude-sonnet-5.5`).
    pub model: &'static str,
    /// USD per **1M** input tokens (as published).
    pub usd_per_1m_input: f64,
    /// USD per **1M** output tokens.
    pub usd_per_1m_output: f64,
    /// Owning provider (`openai`, `anthropic`, `google`, `moonshot`, ...).
    pub provider: &'static str,
    /// Official page where the price was read.
    pub source: &'static str,
    /// Date the price was read (YYYY-MM-DD).
    pub verified_on: &'static str,
    /// Nuance (introductory price, band, context length, ...).
    pub note: &'static str,
}

/// The whole fleet: one row per model, with its source and its date.
pub const FLEET_PRICES: &[FleetPrice] = &[
    FleetPrice {
        model: "gpt-6.2-astra",
        usd_per_1m_input: 8.0,
        usd_per_1m_output: 40.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-6.2-sol",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 10.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-6-astra",
        usd_per_1m_input: 10.0,
        usd_per_1m_output: 50.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-6.1-sol",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 10.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-5.6-sol",
        usd_per_1m_input: 4.0,
        usd_per_1m_output: 20.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "promotional price until 2026-11-30; 8/40 after that",
    },
    FleetPrice {
        model: "gpt-5.6-terra",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 12.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-5.6-luna",
        usd_per_1m_input: 0.2,
        usd_per_1m_output: 1.2,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-5.5",
        usd_per_1m_input: 12.5,
        usd_per_1m_output: 75.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "prompt < 272k tokens; the two old tables disagreed (12.5/75.0 vs 5.0/30.0): the higher value wins so a budget estimate is never optimistic",
    },
    FleetPrice {
        model: "gpt-5.4",
        usd_per_1m_input: 5.0,
        usd_per_1m_output: 30.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "prompt < 272k tokens; the two old tables disagreed (5.0/30.0 vs 1.25/7.5): the higher value wins so a budget estimate is never optimistic",
    },
    FleetPrice {
        model: "gpt-5.4-mini",
        usd_per_1m_input: 0.75,
        usd_per_1m_output: 4.5,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-5.4-nano",
        usd_per_1m_input: 0.2,
        usd_per_1m_output: 1.25,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-5.3",
        usd_per_1m_input: 1.75,
        usd_per_1m_output: 14.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-5.2",
        usd_per_1m_input: 1.75,
        usd_per_1m_output: 14.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-5.1",
        usd_per_1m_input: 2.5,
        usd_per_1m_output: 20.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-19",
        note: "the two old tables disagreed (1.25/10.0 vs 2.5/20.0): the higher value wins so a budget estimate is never optimistic",
    },
    FleetPrice {
        model: "gpt-5",
        usd_per_1m_input: 1.25,
        usd_per_1m_output: 10.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-5-mini",
        usd_per_1m_input: 0.25,
        usd_per_1m_output: 2.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-5-nano",
        usd_per_1m_input: 0.05,
        usd_per_1m_output: 0.4,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-4.1",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 8.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-4.1-mini",
        usd_per_1m_input: 0.4,
        usd_per_1m_output: 1.6,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-4.1-nano",
        usd_per_1m_input: 0.05,
        usd_per_1m_output: 0.2,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-4o",
        usd_per_1m_input: 2.5,
        usd_per_1m_output: 10.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-4o-mini",
        usd_per_1m_input: 0.15,
        usd_per_1m_output: 0.6,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "o3",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 8.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "o3-mini",
        usd_per_1m_input: 1.1,
        usd_per_1m_output: 4.4,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "o4-mini",
        usd_per_1m_input: 1.1,
        usd_per_1m_output: 4.4,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "gpt-6-luna",
        usd_per_1m_input: 0.1,
        usd_per_1m_output: 0.5,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "codex-mini-latest",
        usd_per_1m_input: 1.5,
        usd_per_1m_output: 6.0,
        provider: "openai",
        source: SRC_OPENAI,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "claude-sonnet-5.5",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 10.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "claude-opus-5.5",
        usd_per_1m_input: 4.0,
        usd_per_1m_output: 20.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "claude-haiku-5.5",
        usd_per_1m_input: 0.1,
        usd_per_1m_output: 0.5,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-20",
        note: "prompt <= 100k tokens",
    },
    FleetPrice {
        model: "claude-sonnet-5",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 10.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "claude-opus-5",
        usd_per_1m_input: 5.0,
        usd_per_1m_output: 25.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "claude-opus-4.8",
        usd_per_1m_input: 5.0,
        usd_per_1m_output: 25.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "claude-haiku-4.5",
        usd_per_1m_input: 1.0,
        usd_per_1m_output: 5.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-20",
        note: "",
    },
    FleetPrice {
        model: "claude-fable-5.2",
        usd_per_1m_input: 8.0,
        usd_per_1m_output: 40.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "claude-fable-5.1",
        usd_per_1m_input: 10.0,
        usd_per_1m_output: 50.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "claude-mythos-5.2",
        usd_per_1m_input: 8.0,
        usd_per_1m_output: 40.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "claude-opus-4.5",
        usd_per_1m_input: 5.0,
        usd_per_1m_output: 25.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "claude-opus-4.1",
        usd_per_1m_input: 15.0,
        usd_per_1m_output: 75.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "claude-sonnet-4.6",
        usd_per_1m_input: 3.0,
        usd_per_1m_output: 15.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "claude-sonnet-4.5",
        usd_per_1m_input: 3.0,
        usd_per_1m_output: 15.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "claude-sonnet-4",
        usd_per_1m_input: 3.0,
        usd_per_1m_output: 15.0,
        provider: "anthropic",
        source: SRC_ANTHROPIC,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "gemini-3.8-flash",
        usd_per_1m_input: 1.5,
        usd_per_1m_output: 7.5,
        provider: "google",
        source: SRC_GOOGLE,
        verified_on: "2026-11-20",
        note: "promo 0.75/3.75 until 2026-12-31; 1.50/7.50 from 2027-01-01; the two old tables disagreed (1.5/7.5 vs 0.75/3.75): the higher value wins so a budget estimate is never optimistic",
    },
    FleetPrice {
        model: "gemini-3-pro",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 12.0,
        provider: "google",
        source: SRC_GOOGLE,
        verified_on: "2026-11-19",
        note: "same as gemini-3.1-pro-preview: 2/12 up to 200k input, 4/18 above",
    },
    FleetPrice {
        model: "gemini-3-flash",
        usd_per_1m_input: 0.5,
        usd_per_1m_output: 3.0,
        provider: "google",
        source: SRC_GOOGLE,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "gemini-3-flash-lite",
        usd_per_1m_input: 0.25,
        usd_per_1m_output: 1.5,
        provider: "google",
        source: SRC_GOOGLE,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "gemini-3.1-pro-preview",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 12.0,
        provider: "google",
        source: SRC_GOOGLE,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "gemini-flash",
        usd_per_1m_input: 0.5,
        usd_per_1m_output: 3.0,
        provider: "google",
        source: SRC_GOOGLE,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "gemini-flash-lite",
        usd_per_1m_input: 0.25,
        usd_per_1m_output: 1.5,
        provider: "google",
        source: SRC_GOOGLE,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "kimi-k3.1-pro",
        usd_per_1m_input: 2.0,
        usd_per_1m_output: 10.0,
        provider: "moonshot",
        source: SRC_MOONSHOT,
        verified_on: "2026-11-19",
        note: "direct Moonshot rate (OpenRouter lists another: 0.24/8.40 on 2026-11-16, that is a different route); publishes in CNY with no citable FX source: converted amount (approximate)",
    },
    FleetPrice {
        model: "kimi-k3",
        usd_per_1m_input: 3.0,
        usd_per_1m_output: 15.0,
        provider: "moonshot",
        source: SRC_MOONSHOT,
        verified_on: "2026-11-19",
        note: "direct Moonshot rate; the provider publishes in CNY and there is no citable FX source: converted amount (approximate)",
    },
    FleetPrice {
        model: "kimi-k2.7-code",
        usd_per_1m_input: 0.95,
        usd_per_1m_output: 4.0,
        provider: "moonshot",
        source: SRC_MOONSHOT,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "kimi-k2.6",
        usd_per_1m_input: 0.95,
        usd_per_1m_output: 4.0,
        provider: "moonshot",
        source: SRC_MOONSHOT,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "kimi-k2.5",
        usd_per_1m_input: 0.6,
        usd_per_1m_output: 3.0,
        provider: "moonshot",
        source: SRC_MOONSHOT,
        verified_on: "2026-11-19",
        note: "",
    },
    FleetPrice {
        model: "minimax-m3.1-flash",
        usd_per_1m_input: 0.15,
        usd_per_1m_output: 0.6,
        provider: "minimax",
        source: SRC_MINIMAX,
        verified_on: "2026-11-20",
        note: "short rate (context <=512k); above it costs double",
    },
    FleetPrice {
        model: "minimax-m3",
        usd_per_1m_input: 0.3,
        usd_per_1m_output: 1.2,
        provider: "minimax",
        source: SRC_MINIMAX,
        verified_on: "2026-11-20",
        note: "short rate (context <=512k) with a permanent 50% discount; above it costs double",
    },
    FleetPrice {
        model: "deepseek-flash",
        usd_per_1m_input: 0.3,
        usd_per_1m_output: 1.2,
        provider: "deepseek",
        source: SRC_DEEPSEEK,
        verified_on: "2026-11-19",
        note: "peak rate (deliberately conservative); off-peak is half (0.15/0.60); the two old tables disagreed (0.15/0.6 vs 0.3/1.2): the higher value wins so a budget estimate is never optimistic",
    },
    FleetPrice {
        model: "deepseek-v4-pro",
        usd_per_1m_input: 1.32,
        usd_per_1m_output: 3.96,
        provider: "deepseek",
        source: SRC_DEEPSEEK,
        verified_on: "2026-11-19",
        note: "peak rate (deliberately conservative); off-peak is half (0.66/1.98); the two old tables disagreed (0.66/1.98 vs 1.32/3.96): the higher value wins so a budget estimate is never optimistic",
    },
    FleetPrice {
        model: "deepseek-chat",
        usd_per_1m_input: 0.3,
        usd_per_1m_output: 1.2,
        provider: "deepseek",
        source: SRC_DEEPSEEK,
        verified_on: "2026-11-19",
        note: "alias retired on 2026-07-24; kept at the current Flash price",
    },
    FleetPrice {
        model: "deepseek-reasoner",
        usd_per_1m_input: 0.3,
        usd_per_1m_output: 1.2,
        provider: "deepseek",
        source: SRC_DEEPSEEK,
        verified_on: "2026-11-19",
        note: "alias retired on 2026-07-24; kept at the current Flash price",
    },];

/// Models the fleet uses that **cannot** be quoted from a citable source, so
/// they stay *unknown* (the router penalises them, it never treats them as 0).
pub const UNPRICED_WITH_REASON: &[(&str, &str)] = &[
    (
        "mistral-small-latest",
        "no official pricing page consulted in this capture",
    ),
    (
        "mistral-free",
        "no official pricing page consulted in this capture",
    ),
    ("grok", "no official pricing page consulted in this capture"),
    ("gpt-oss-120b", "open weights: served locally, no API price"),
    ("claude-code", "client alias, not a billable model"),
];

/// A SUBSCRIPTION plan: what the user pays per month for a flat price.
///
/// MEASURED (2026-12-03): el jefe pidio "precios de tokens y tambien de
/// suscripciones".  Con una suscripcion el coste MARGINAL de cada token es
/// 0 (ya esta pagado): el router tiene que tratar esas cuentas como
/// gratuitas, que es justo lo que decide que un plan de pago no se gasta.
///
/// The prices are the US list prices published by each vendor; the source
/// and the date they were read are in every row (nothing is invented).
pub struct Subscription {
    pub id: &'static str,
    pub provider: &'static str,
    pub name: &'static str,
    pub usd_per_month: f64,
    pub source: &'static str,
    pub verified_on: &'static str,
    pub note: &'static str,
}

/// The subscription plans (the flat prices).
pub const SUBSCRIPTIONS: &[Subscription] = &[
    Subscription {
        id: "chatgpt-plus",
        provider: "openai",
        name: "ChatGPT Plus",
        usd_per_month: 20.0,
        source: "https://openai.com/chatgpt/pricing/",
        verified_on: "2026-11-01",
        note: "US list price; with a subscription the marginal cost per token is 0",
    },
    Subscription {
        id: "chatgpt-pro",
        provider: "openai",
        name: "ChatGPT Pro",
        usd_per_month: 200.0,
        source: "https://openai.com/chatgpt/pricing/",
        verified_on: "2026-11-01",
        note: "three tiers (100, 200 and 500 USD/month); this is the middle one",
    },
    Subscription {
        id: "claude-pro",
        provider: "anthropic",
        name: "Claude Pro",
        usd_per_month: 20.0,
        source: "https://www.anthropic.com/pricing",
        verified_on: "2026-11-01",
        note: "17 USD/month on the annual plan",
    },
    Subscription {
        id: "claude-max",
        provider: "anthropic",
        name: "Claude Max",
        usd_per_month: 100.0,
        source: "https://www.anthropic.com/pricing",
        verified_on: "2026-11-01",
        note: "the top tier starts at about 100 USD/month (there is also a 20x tier)",
    },
    Subscription {
        id: "google-ai-pro",
        provider: "google",
        name: "Google AI Pro",
        usd_per_month: 19.99,
        source: "https://one.google.com/about/google-ai-plans/",
        verified_on: "2026-11-01",
        note: "the Gemini Advanced plan",
    },
    Subscription {
        id: "google-ai-plus",
        provider: "google",
        name: "Google AI Plus",
        usd_per_month: 4.99,
        source: "https://one.google.com/about/google-ai-plans/",
        verified_on: "2026-11-01",
        note: "the entry plan",
    },
    Subscription {
        id: "microsoft-365-copilot",
        provider: "microsoft",
        name: "Microsoft 365 Copilot",
        usd_per_month: 9.99,
        source: "https://www.microsoft.com/microsoft-365",
        verified_on: "2026-11-01",
        note: "bundled with Microsoft 365",
    },
];

/// The subscription book: what the UI and the router read.
///
/// A subscription has a marginal cost of 0 (it is already paid), so the
/// accounts that use one must not be charged per token.
pub fn subscription_book() -> Value {
    let planes: Vec<Value> = SUBSCRIPTIONS
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "provider": s.provider,
                "name": s.name,
                "usd_per_month": s.usd_per_month,
                "usd_per_token_marginal": 0.0,
                "source": s.source,
                "verified_on": s.verified_on,
                "note": s.note,
            })
        })
        .collect();
    let proveedores: Vec<&str> = {
        let mut v: Vec<&str> = SUBSCRIPTIONS.iter().map(|s| s.provider).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    json!({
        "ok": true,
        "total": SUBSCRIPTIONS.len(),
        "providers": proveedores,
        "plans": planes,
        "note": "with a subscription the marginal cost of each token is 0: the plan is already paid",
    })
}

/// Canonical key of a model name: lower case, and a dash **between digits**
/// is a version separator (`claude-sonnet-5-5` and `claude-sonnet-5.5` are the
/// same model).  A dash before a word belongs to the name
/// (`gpt-6.2-astra` stays as it is).
pub fn canonical_key(model: &str) -> String {
    let chars: Vec<char> = model.trim().to_ascii_lowercase().chars().collect();
    let mut out = String::with_capacity(chars.len());
    for (i, ch) in chars.iter().enumerate() {
        if *ch == '-' && i > 0 && chars[i - 1].is_ascii_digit() {
            let next_is_digit = chars
                .get(i + 1)
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false);
            if next_is_digit {
                out.push('.');
                continue;
            }
        }
        out.push(*ch);
    }
    out
}

/// Dashed spelling of a canonical name (`claude-sonnet-5.5` becomes
/// `claude-sonnet-5-5`): providers publish both spellings.
pub fn dashed_alias(model: &str) -> String {
    let chars: Vec<char> = model.chars().collect();
    let mut out = String::with_capacity(chars.len());
    for (i, ch) in chars.iter().enumerate() {
        if *ch == '.' && i > 0 && chars[i - 1].is_ascii_digit() {
            let next_is_digit = chars
                .get(i + 1)
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false);
            if next_is_digit {
                out.push('-');
                continue;
            }
        }
        out.push(*ch);
    }
    out
}

/// Price of a model in the canonical table.
///
/// Accepts the exact name, the dashed spelling, a vendor prefix
/// (`openai/gpt-5`) and names with a date suffix
/// (`gpt-4o-mini-2025-01-01`).  The **longest** matching row wins
/// (`claude-opus-4.5` over `claude-opus-4`).
pub fn lookup(model: &str) -> Option<&'static FleetPrice> {
    let m = canonical_key(model);
    if m.is_empty() {
        return None;
    }
    if let Some(hit) = lookup_key(&m) {
        return Some(hit);
    }
    // Vendor prefix: "openai/gpt-5" -> "gpt-5".
    if let Some(idx) = m.rfind('/') {
        return lookup_key(&m[idx + 1..]);
    }
    None
}

/// Longest-prefix search over the canonical table.
fn lookup_key(key: &str) -> Option<&'static FleetPrice> {
    let mut best: Option<&'static FleetPrice> = None;
    let mut best_len = 0usize;
    for p in FLEET_PRICES {
        let pk = canonical_key(p.model);
        if key.starts_with(&pk) && pk.len() > best_len {
            best = Some(p);
            best_len = pk.len();
        }
    }
    best
}

/// Human readable provenance of a row: `URL (captured DATE) - note`.
pub fn source_note(p: &FleetPrice) -> String {
    let mut s = format!("{} (captured {})", p.source, p.verified_on);
    if !p.note.is_empty() {
        s.push_str(" - ");
        s.push_str(p.note);
    }
    s
}

/// The price book of the fleet: one entry per model, with its source.
///
/// This is **the** book: the delegation engine, the spend ledger and the
/// cockpit all use it, so a price can never drift between components.
pub fn fleet_price_book() -> PriceBook {
    let mut pb = PriceBook::new();
    for p in FLEET_PRICES {
        let src = source_note(p);
        pb = pb.with_source(
            p.model,
            p.usd_per_1m_input / 1000.0,
            p.usd_per_1m_output / 1000.0,
            &src,
        );
        // The dashed spelling resolves to the same price.
        let alias = dashed_alias(p.model);
        if alias != p.model {
            pb = pb.with_source(
                &alias,
                p.usd_per_1m_input / 1000.0,
                p.usd_per_1m_output / 1000.0,
                &src,
            );
        }
    }
    // What cannot be cited is registered WITHOUT source => NO VERIFICADO.
    for (model, _reason) in UNPRICED_WITH_REASON {
        pb = pb.without_source(model);
    }
    pb
}

/// Why a model has no price (it is not in the table).
pub fn unpriced_reason(model: &str) -> Option<&'static str> {
    UNPRICED_WITH_REASON
        .iter()
        .find(|(m, _)| *m == model)
        .map(|(_, r)| *r)
}

/// Cost of a call with the fleet price book.
pub fn fleet_cost(model: &str, tokens_in: u64, tokens_out: u64) -> Cost {
    let pb = fleet_price_book();
    let exact = pb.cost_of(model, tokens_in, tokens_out);
    if exact.is_verified() {
        return exact;
    }
    // Aliases and vendor prefixes: "claude-sonnet-5-5", "openai/gpt-5".
    match lookup(model) {
        Some(p) => pb.cost_of(p.model, tokens_in, tokens_out),
        None => exact,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_conversion_de_1m_a_1k_es_correcta() {
        // gpt-4o-mini: 0.15 USD / 1M input and 0.60 USD / 1M output
        // => 0.00015 + 0.0006 USD per 1K of each.
        // A call of 1,000 input and 1,000 output tokens costs
        // 0.00015 + 0.0006 = 0.00075 USD.
        let pb = fleet_price_book();
        let c = pb.cost_of("gpt-4o-mini", 1_000, 1_000);
        assert!(c.is_verified(), "it must have a verifiable price");
        assert!(
            (c.usd.unwrap() - 0.00075).abs() < 1e-12,
            "cost: {:?}",
            c.usd
        );
        // The source carries the official URL and the date.
        let src = c.source.unwrap();
        assert!(
            src.contains("platform.openai.com/docs/pricing"),
            "src: {}",
            src
        );
        assert!(src.contains(CAPTURED_AT), "src: {}", src);
    }

    #[test]
    fn lo_sin_fuente_queda_no_verificado_y_no_es_cero() {
        let pb = fleet_price_book();
        let c = pb.cost_of("mistral-small-latest", 1_000, 1_000);
        assert!(!c.is_verified());
        assert!(c.usd.is_none(), "never 0 as if it were free");
        assert!(c.note.contains("NO VERIFICADO"));
        assert!(unpriced_reason("mistral-small-latest").is_some());
        // A model that does not exist either.
        let c2 = pb.cost_of("modelo-inventado", 1_000, 1_000);
        assert!(c2.usd.is_none());
    }

    #[test]
    fn el_libro_cubre_los_modelos_de_la_flota_con_precio() {
        let pb = fleet_price_book();
        for m in [
            "gpt-6.2-sol",
            "gpt-5.6-sol",
            "claude-sonnet-5.5",
            "claude-sonnet-5-5",
            "gemini-3.8-flash",
            "minimax-m3.1-flash",
            "deepseek-flash",
        ] {
            let c = pb.cost_of(m, 1_000, 1_000);
            assert!(c.is_verified(), "{} should have a price", m);
        }
    }

    #[test]
    fn la_tabla_no_tiene_modelos_repetidos() {
        let mut names: Vec<&str> = FLEET_PRICES.iter().map(|p| p.model).collect();
        names.sort();
        let before = names.len();
        names.dedup();
        assert_eq!(
            before,
            names.len(),
            "the canonical table has a duplicated model"
        );
    }

    #[test]
    fn las_fechas_de_captura_son_las_dos_declaradas() {
        // The merged table keeps the capture date of each row: the newest one
        // and the previous one (the rows that came from the delegation table).
        assert!(FLEET_PRICES.iter().any(|p| p.verified_on == CAPTURED_AT));
        assert!(FLEET_PRICES
            .iter()
            .any(|p| p.verified_on == CAPTURED_AT_PREV));
        assert!(FLEET_PRICES
            .iter()
            .all(|p| p.verified_on == CAPTURED_AT || p.verified_on == CAPTURED_AT_PREV));
    }

    #[test]
    fn la_tabla_cubre_los_dos_catalogos_anteriores() {
        // The two historical lists had 37 and 49 models; the canonical one
        // holds their union, so no model is silently lost in the merge.
        assert!(
            FLEET_PRICES.len() >= 60,
            "the table shrank: {}",
            FLEET_PRICES.len()
        );
        for m in [
            "gpt-6.2-sol",
            "gpt-6-luna",
            "claude-opus-4.8",
            "claude-mythos-5.2",
            "gemini-3.1-pro-preview",
            "kimi-k3.1-pro",
            "deepseek-reasoner",
            "codex-mini-latest",
            "o4-mini",
            "gpt-4.1-nano",
        ] {
            assert!(lookup(m).is_some(), "{} must be in the canonical table", m);
        }
    }

    #[test]
    fn los_conflictos_se_resuelven_con_el_valor_mayor() {
        // The two old lists disagreed on six models; the canonical row takes
        // the higher figure and says so in the note.
        for (model, i, o) in [
            ("gpt-5.5", 12.5, 75.0),
            ("gpt-5.4", 5.0, 30.0),
            ("gpt-5.1", 2.5, 20.0),
            ("gemini-3.8-flash", 1.5, 7.5),
            ("deepseek-flash", 0.30, 1.20),
            ("deepseek-v4-pro", 1.32, 3.96),
        ] {
            let p = lookup(model).unwrap_or_else(|| panic!("{} is missing", model));
            assert_eq!(p.usd_per_1m_input, i, "{}", model);
            assert_eq!(p.usd_per_1m_output, o, "{}", model);
            assert!(
                p.note.contains("disagreed"),
                "{} must document the conflict: {}",
                model,
                p.note
            );
        }
    }

    #[test]
    fn los_alias_con_guiones_valen_lo_mismo() {
        let a = fleet_cost("claude-sonnet-5.5", 1_000, 1_000);
        let b = fleet_cost("claude-sonnet-5-5", 1_000, 1_000);
        assert!(a.is_verified() && b.is_verified());
        assert_eq!(a.usd, b.usd);
        assert!(lookup("claude-sonnet-5-5").is_some());
    }

    #[test]
    fn el_lookup_acepta_prefijo_de_vendedor_y_fecha() {
        assert_eq!(lookup("openai/gpt-5.6-sol").unwrap().model, "gpt-5.6-sol");
        assert_eq!(
            lookup("gpt-4o-mini-2025-01-01").unwrap().model,
            "gpt-4o-mini"
        );
        assert!(lookup("modelo-inventado").is_none());
    }

    #[test]
    fn kimi_cuesta_con_el_matiz_cny_escrito() {
        let p = lookup("kimi-k3").expect("kimi-k3 has a price");
        assert!(
            p.note.contains("CNY"),
            "the CNY nuance must be written down: {}",
            p.note
        );
        assert!(fleet_cost("kimi-k3", 1_000, 1_000).is_verified());
    }
}
