# F3 — Fleet price table (the ONLY one, with source and date)


> **What this is:** F3, the price table of the fleet: the only one, with the source of every price and the models without a citable price.
> **Who should read it:** an engineer who changes the loop, the providers or the harness.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> Referencia: [`historico/MASTER_PLAN_V16.md`](historico/MASTER_PLAN_V16.md) (fase **F3**).
> No es un plan: es el **enumerado de modelos con su `source`** que el
> `PriceBook` consume (`rust-core/src/price_table.rs`).

**Antes de 2026-12-03 había DOS tablas** en el repo: `price_table::FLEET_PRICES`
(37 modelos) y `delegate::PRICING_TABLE` (49 modelos), más dos copias más de la
misma información (`delegate::PRICING_SOURCES` y `delegate::PRICING_OVERRIDES`).
Discrepaban en **seis modelos**, y el motor de delegación y el libro de gasto
podían precio el mismo modelo de forma distinta. Ahora hay **una sola tabla**
(`price_table::FLEET_PRICES`, 60 modelos) y todo el mundo la consulta.

**Regla**: no se inventa una cifra. Cada precio viene de la página oficial
del proveedor, con la URL y la **fecha de captura**. Lo que no se puede citar
**no entra** ⇒ el `PriceBook` lo marca *desconocido* y el router lo penaliza
(`NO VERIFICADO`), nunca `0`.

**Unidades**: los proveedores publican **USD por 1M de tokens**; el `PriceBook`
trabaja **por 1K** ⇒ conversión ÷1000 (`price_table.rs` lo hace y hay un test
que lo fija: confundir 1M con 1K = 1000× de más en el coste).

**Regla de fusión**: cuando las dos tablas viejas discrepaban, gana el valor
**más alto** ⇒ una estimación de presupuesto nunca es optimista. La nota de la
fila dice qué dos cifras estaban en conflicto.

## Con precio citable

| Proveedor | Modelo | USD/1M in | USD/1M out | Fuente | Verificado | Matiz |
|---|---|---|---|---|---|---|
| OpenAI | `gpt-6.2-astra` | 8 | 40 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-6.2-sol` | 2 | 10 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-6-astra` | 10 | 50 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-6.1-sol` | 2 | 10 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-5.6-sol` | 4 | 20 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 | promotional price until 2026-11-30; 8/40 after that |
| OpenAI | `gpt-5.6-terra` | 2 | 12 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-5.6-luna` | 0.2 | 1.2 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-5.5` | 12.5 | 75 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 | prompt < 272k tokens; the two old tables disagreed (12.5/75.0 vs 5.0/30.0): the higher value wins so a budget estimate is never optimistic |
| OpenAI | `gpt-5.4` | 5 | 30 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 | prompt < 272k tokens; the two old tables disagreed (5.0/30.0 vs 1.25/7.5): the higher value wins so a budget estimate is never optimistic |
| OpenAI | `gpt-5.4-mini` | 0.75 | 4.5 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-5.4-nano` | 0.2 | 1.25 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-5.3` | 1.75 | 14 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-5.2` | 1.75 | 14 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-5.1` | 2.5 | 20 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-19 | the two old tables disagreed (1.25/10.0 vs 2.5/20.0): the higher value wins so a budget estimate is never optimistic |
| OpenAI | `gpt-5` | 1.25 | 10 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-5-mini` | 0.25 | 2 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-5-nano` | 0.05 | 0.4 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-4.1` | 2 | 8 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-4.1-mini` | 0.4 | 1.6 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-4.1-nano` | 0.05 | 0.2 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-4o` | 2.5 | 10 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-4o-mini` | 0.15 | 0.6 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `o3` | 2 | 8 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `o3-mini` | 1.1 | 4.4 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `o4-mini` | 1.1 | 4.4 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-20 |  |
| OpenAI | `gpt-6-luna` | 0.1 | 0.5 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-19 |  |
| OpenAI | `codex-mini-latest` | 1.5 | 6 | [platform.openai.com/docs/pricing](https://platform.openai.com/docs/pricing) | 2026-11-19 |  |
| Anthropic | `claude-sonnet-5.5` | 2 | 10 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-20 |  |
| Anthropic | `claude-opus-5.5` | 4 | 20 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-20 |  |
| Anthropic | `claude-haiku-5.5` | 0.1 | 0.5 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-20 | prompt <= 100k tokens |
| Anthropic | `claude-sonnet-5` | 2 | 10 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-20 |  |
| Anthropic | `claude-opus-5` | 5 | 25 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-20 |  |
| Anthropic | `claude-opus-4.8` | 5 | 25 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-20 |  |
| Anthropic | `claude-haiku-4.5` | 1 | 5 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-20 |  |
| Anthropic | `claude-fable-5.2` | 8 | 40 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-19 |  |
| Anthropic | `claude-fable-5.1` | 10 | 50 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-19 |  |
| Anthropic | `claude-mythos-5.2` | 8 | 40 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-19 |  |
| Anthropic | `claude-opus-4.5` | 5 | 25 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-19 |  |
| Anthropic | `claude-opus-4.1` | 15 | 75 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-19 |  |
| Anthropic | `claude-sonnet-4.6` | 3 | 15 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-19 |  |
| Anthropic | `claude-sonnet-4.5` | 3 | 15 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-19 |  |
| Anthropic | `claude-sonnet-4` | 3 | 15 | [docs.anthropic.com/…/pricing](https://docs.anthropic.com/en/docs/about-claude/pricing) | 2026-11-19 |  |
| Google | `gemini-3.8-flash` | 1.5 | 7.5 | [aistudio.google.com/docs/pricing](https://aistudio.google.com/docs/pricing) | 2026-11-20 | promo 0.75/3.75 until 2026-12-31; 1.50/7.50 from 2027-01-01; the two old tables disagreed (1.5/7.5 vs 0.75/3.75): the higher value wins so a budget estimate is never optimistic |
| Google | `gemini-3-pro` | 2 | 12 | [aistudio.google.com/docs/pricing](https://aistudio.google.com/docs/pricing) | 2026-11-19 | same as gemini-3.1-pro-preview: 2/12 up to 200k input, 4/18 above |
| Google | `gemini-3-flash` | 0.5 | 3 | [aistudio.google.com/docs/pricing](https://aistudio.google.com/docs/pricing) | 2026-11-19 |  |
| Google | `gemini-3-flash-lite` | 0.25 | 1.5 | [aistudio.google.com/docs/pricing](https://aistudio.google.com/docs/pricing) | 2026-11-19 |  |
| Google | `gemini-3.1-pro-preview` | 2 | 12 | [aistudio.google.com/docs/pricing](https://aistudio.google.com/docs/pricing) | 2026-11-19 |  |
| Google | `gemini-flash` | 0.5 | 3 | [aistudio.google.com/docs/pricing](https://aistudio.google.com/docs/pricing) | 2026-11-19 |  |
| Google | `gemini-flash-lite` | 0.25 | 1.5 | [aistudio.google.com/docs/pricing](https://aistudio.google.com/docs/pricing) | 2026-11-19 |  |
| Moonshot | `kimi-k3.1-pro` | 2 | 10 | [platform.kimi.ai/docs/pricing](https://platform.kimi.ai/docs/pricing) | 2026-11-19 | direct Moonshot rate (OpenRouter lists another: 0.24/8.40 on 2026-11-16, that is a different route); publishes in CNY with no citable FX source: converted amount (approximate) |
| Moonshot | `kimi-k3` | 3 | 15 | [platform.kimi.ai/docs/pricing](https://platform.kimi.ai/docs/pricing) | 2026-11-19 | direct Moonshot rate; the provider publishes in CNY and there is no citable FX source: converted amount (approximate) |
| Moonshot | `kimi-k2.7-code` | 0.95 | 4 | [platform.kimi.ai/docs/pricing](https://platform.kimi.ai/docs/pricing) | 2026-11-19 |  |
| Moonshot | `kimi-k2.6` | 0.95 | 4 | [platform.kimi.ai/docs/pricing](https://platform.kimi.ai/docs/pricing) | 2026-11-19 |  |
| Moonshot | `kimi-k2.5` | 0.6 | 3 | [platform.kimi.ai/docs/pricing](https://platform.kimi.ai/docs/pricing) | 2026-11-19 |  |
| MiniMax | `minimax-m3.1-flash` | 0.15 | 0.6 | [platform.minimax.io/docs/pricing/overview](https://platform.minimax.io/docs/pricing/overview) | 2026-11-20 | short rate (context <=512k); above it costs double |
| MiniMax | `minimax-m3` | 0.3 | 1.2 | [platform.minimax.io/docs/pricing/overview](https://platform.minimax.io/docs/pricing/overview) | 2026-11-20 | short rate (context <=512k) with a permanent 50% discount; above it costs double |
| DeepSeek | `deepseek-flash` | 0.3 | 1.2 | [api-docs.deepseek.com/…/pricing](https://api-docs.deepseek.com/quick_start/pricing) | 2026-11-19 | peak rate (deliberately conservative); off-peak is half (0.15/0.60); the two old tables disagreed (0.15/0.6 vs 0.3/1.2): the higher value wins so a budget estimate is never optimistic |
| DeepSeek | `deepseek-v4-pro` | 1.32 | 3.96 | [api-docs.deepseek.com/…/pricing](https://api-docs.deepseek.com/quick_start/pricing) | 2026-11-19 | peak rate (deliberately conservative); off-peak is half (0.66/1.98); the two old tables disagreed (0.66/1.98 vs 1.32/3.96): the higher value wins so a budget estimate is never optimistic |
| DeepSeek | `deepseek-chat` | 0.3 | 1.2 | [api-docs.deepseek.com/…/pricing](https://api-docs.deepseek.com/quick_start/pricing) | 2026-11-19 | alias retired on 2026-07-24; kept at the current Flash price |
| DeepSeek | `deepseek-reasoner` | 0.3 | 1.2 | [api-docs.deepseek.com/…/pricing](https://api-docs.deepseek.com/quick_start/pricing) | 2026-11-19 | alias retired on 2026-07-24; kept at the current Flash price |

**Fechas de captura**: 2026-11-20 (la última) y 2026-11-19 (las filas que
venían de la tabla de delegación). Los precios cambian: hay que re-capturar y
re-commitear la tabla (con la nueva fecha) o el coste medido se queda viejo.

## Sin precio citable (⇒ `NO VERIFICADO`, el router los penaliza)

| Modelo | Motivo |
|---|---|
| `mistral-small-latest`, `mistral-free` | sin página de precios oficial consultada en esta captura |
| `grok` | sin página de precios oficial consultada en esta captura |
| `gpt-oss-120b` | pesos abiertos: se sirve en local, no hay precio por API |
| `claude-code` | alias de cliente, no es un modelo facturable |

> Kimi sí entra: el proveedor publica en CNY y **no hay fuente de tipo de
> cambio**, así que el importe va marcado como *convertido (aproximado)* en la
> nota de la fila, en vez de aparecer como desconocido.

## Cómo se usa

```rust
use megadaemon_core::price_table::fleet_price_book;
let precios = fleet_price_book();      // ya con source + fecha en cada entrada
let coste = precios.cost_of("gpt-6.2-sol", tokens_in, tokens_out);
// coste.usd      -> Some(..) si hay fuente
// coste.source   -> "https://... (captured 2026-11-20) - <matiz>"
// coste.note     -> "NO VERIFICADO: ..." si no la hay
```

El mismo libro lo usan el motor de delegación (`delegate::price_book`), el
libro de gasto (`providers::record_daily_spend`) y el cockpit: **no puede
haber dos precios para el mismo modelo**.

Para añadir un precio: una fila en `FLEET_PRICES` (`price_table.rs`) **con su
URL y su fecha** ⇒ y el test `el_libro_cubre_los_modelos_de_la_flota_con_precio`
avisa si un modelo de la flota se queda sin cotizar.
