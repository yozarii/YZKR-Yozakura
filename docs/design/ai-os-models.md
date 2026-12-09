# AI OS: model setup

Status: **design (no code yet)** · Updated: 2026-12-07

Tracked in issue #1. Foundation doc: [ai-os.md](ai-os.md). Prices checked on OpenRouter on 2026-11-29 and 2026-12-01; prices move, so re-check before relying on them.

## Idea

Most OS events (a new tab, a saved file, a command) don't need a language model. A cheap decider picks a bucket or escalates, and bigger models only run when needed. Rules first, models second.

## Start small

Build in this order and add a tier only when real usage shows a slow or expensive spot:

1. Plain rules (extensions, known folders, known tab groups). No model.
2. Tier 1, the decider, for what rules can't settle.
3. One general model with tools for everything else.
4. Tiers 2 to 4 below, only if needed.

## Tiers

| Tier | Job | Model on OpenRouter | Price per 1M tokens (in / out) |
| :-- | :-- | :-- | :-- |
| 1 Router | Classify an event, pick a bucket or a tier. No text generated. | `perplexity/pplx-decider-flash-v1.3` (`pplx-decider-v1.3` for screenshots) | free now; v1.2 Flash was $0.01 / $0 |
| 2 Labeler | Short names and tags when nothing fits. | `openai/gpt-5-nano` or `google/gemini-2.5-flash-lite` | $0.05 / $0.40 or $0.10 / $0.40 |
| 3 Executor | One or two tool calls on short context. | `deepseek/deepseek-v4.1-flash` or `z-ai/glm-5.3-flash` | $0.051 / $0.567 or $0.15 / $0.50 |
| 4 Librarian | Full documents, many chained tool calls. | `anthropic/claude-haiku-5.5` | $0.10 / $0.50, cache reads $0.01 |

Assumed traffic split (a guess, to be replaced by measured data): 80% Tier 1, 14% Tier 2, 4.5% Tier 3, 1.5% Tier 4.

Corrections to the original blueprint:

- The deciders exist, but v1.3 is free on OpenRouter as a launch promotion (live since Nov 12) and may become paid.
- GPT-5 Nano is $0.05 / $0.40, not $0.025 / $0.20 (that is the batch price, available as `:batch`).
- The "100K context cliff" for Haiku 5.5 is not shown on OpenRouter (one price, 1M context). Not relied on.
- The intro said 30,000 events a day; the table used 30,000 a month. This doc uses **30,000 a month**.

## Monthly cost at 30,000 events

| Tier | Calls | Tokens per call | Cost |
| :-- | --: | :-- | --: |
| 1 | 24,000 | 600 in | $0 now, $0.14 at v1.2 Flash price |
| 2 | 4,200 | 400 in, 20 out | $0.12 to $0.20 |
| 3 | 1,350 | 800 in, 80 out | $0.12 to $0.22 |
| 4 | 450 | 3,000 in (about two thirds cached), 350 out | $0.13 to $0.21 |
| Total | 30,000 | | about $0.37 to $0.77 |

Low end assumes free Tier 1, cheapest options, caching. High end assumes paid Tier 1 and no caching. Add the credit fee below. Overnight cleanup can use the `:batch` variants at about half price.

## Gateway: OpenRouter

One key and one bill for all four tiers, instead of four provider accounts. Reasons:

- Both v1.3 deciders are there and currently free.
- Zero data retention is available on all plans at no charge.
- Claude prompt caching works through `cache_control`; cache reads are billed at 0.1x input.
- No markup on model prices. Fee: **5.5% of each credit purchase, minimum $0.80** (card payments).

Alternative: Vercel AI Gateway. No markup, an EU endpoint and zero data retention on every account, but retention costs $0.10 per 1,000 requests (about $3 at 30,000 events) and the deciders are not free. It wins only with EU-only routing needs or much heavier use.

Risk: if the free deciders end, Tier 1 costs about $0.14 a month. Re-check pricing before relying on "free".

## Resilience, privacy tiers and guardrails

### Schema-constrained fallback for Tier 1 outages
Both Perplexity deciders (`pplx-decider-*`) and `liquid/d1.3-ultra` are served by a **single upstream provider** and can rate-limit or go offline. Every caller goes through one client interface with automatic fallback:

1. **Primary:** Tier 1 decision model (strict closed option set, no free text).
2. **Fallback:** Tier 2 model called with strict structured output (`response_format` JSON schema constraining `choice` to the closed option keys + `none_of_these`, reasoning off, `max_tokens` tightly capped).
3. **Hard degrade:** if both fail or time out, fall back cleanly to deterministic rules or hold the item in `Inbox/` / ask the user — never stall an interactive workflow or silently misfile.

### Data-privacy tiers
Every request is tagged with a privacy tier enforced in code before any network call is made:

| Tier | What it covers | Allowed routing |
| :-- | :-- | :-- |
| **Public** | Public package names, open-web candidate titles/URLs, public repo metadata | Free tiers OK (e.g. `kaika`'s free Gemini key, OpenRouter free promotions) |
| **Personal vault** | Obsidian notes, Kura packages, personal life & everyday chats, session logs, private project context | **Zero Data Retention (ZDR) mandatory** (`data_collection: "deny"`, ZDR-verified OpenRouter providers only; **never** routed to Google AI Studio free tier or other free training tiers) |
| **Secrets** | API keys, passwords, `np` vault items, private keys, personal admin/ID documents | **Local-only — never sent to any cloud model.** Deterministic secret scanner blocks requests containing secret patterns before egress |

### Local spend and request circuit breaker
Because an event-driven OS daemon can accidentally trigger a loop (e.g. a file watcher firing repeatedly), the local gateway client enforces hard caps independently of OpenRouter's balance:

- **Per-hour cap:** e.g. `300` requests / `$0.25` estimated spend.
- **Per-day cap:** e.g. `2,000` requests / `$1.00` estimated spend.
- **On trip:** refuse new cloud calls, log the offending caller and rate, post one macOS notification, and degrade all callers to rules-only / `Inbox/` holding until the window resets or the user acknowledges it.

## Candidates added 2026-12-01 (checked on OpenRouter, test before adopting)

- **`liquid/d1.3-ultra`** (Tier 1): decision model, no text output. $0.042 in / free out, 66K context, text and images, about 0.28 s latency, one provider, not in EU in-region routing. About $0.60 a month at 24,000 routing calls. Test against the Perplexity deciders on real examples.
- **`deepseek/deepseek-v4.1-flash`** (Tiers 2 and 3, autocomplete test): cheapest provider $0.051 / $0.567, most $0.12 to $0.30 in and $0.50 to $1.20 out; 1M context, text and images; best providers about 0.14 to 0.24 s latency. Pin a fast US provider; tool-call reliability varies by provider; turn reasoning off for quick tasks.
- **`tencent/hy4-flash`** (cheap fallback for bulk or very long context): $0.05 to $0.07 in / $0.20 to $0.28 out, cached input $0.003, 1M context, best latency about 0.68 s. Weaker on agentic coding. Pin US providers and zero data retention.
- Autocomplete needs about 0.3 s; test a pinned DeepSeek provider and, if it fails, a small local model.
- Realistic total with autocomplete: about $1 to $3 a month, so one larger top-up lasts months.

## Top-up plan

Budget: about €4 to €5 a month, which is roughly 5 times the base estimate above (and still comfortably above the $1 to $3 autocomplete estimate).

- Top-ups happen **only on Mondays, manually**: check the OpenRouter balance and top up if it is under $1.
- No auto top-up. It fires whenever the balance drops, on any day.
- Because of the $0.80 minimum fee, any purchase under about $14.50 pays a flat $0.80. A $5 top-up therefore costs about 16% in fees, and fewer, larger top-ups are cheaper. At the estimated spend, a larger top-up lasts several months, so a monthly top-up is not needed.
- After the first week of real use, compare actual spend to the table and adjust.
- An optional weekly Monday reminder to check the balance has been offered but is not set up yet.
