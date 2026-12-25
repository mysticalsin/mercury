# CI Runner Platform Evaluation: Stock GitHub Actions vs. Blacksmith vs. Depot

Evaluated for `mysticalsin/mercury` (private Rust + Tauri v2 + Vite/Vitest desktop repository) as of December 2026.

## Summary Recommendation

- **Recommended primary upgrade: Blacksmith** (the same runner platform powering `pingdotgg/t3code`'s ~2m CI and ~9m 6-platform releases) — **2x faster per-core bare-metal CPUs**, **4x faster colocated Actions cache (25 GB/repo free)**, **zero base subscription fee**, **3,000 free 2-vCPU Linux minutes/month ($12/mo credit)**, and **27–33% lower per-minute Linux rates** than stock GitHub Actions.
- **Critical prerequisite (account type):** `mysticalsin/mercury` is currently owned by personal GitHub account `mysticalsin` (`type: User`). Because of GitHub's organization-level runner registration API, **both Blacksmith and Depot GitHub Actions Runners require the repository to live in a GitHub Organization** (a GitHub Free Organization costs $0).
  - If you prefer **not** to transfer the repo to a GitHub Organization, **Depot CI** (Depot's standalone CI engine, distinct from Depot GHA runners) supports personal accounts for Linux workflows on its $20/mo Developer plan — or you can stay on stock GitHub Actions after merging PRs 1–5 (which already cut CI/Release time ~3.5x on stock runners!).

## Platform Comparison (December 2026 Published Rates)

| Dimension | Stock GitHub Actions (Current) | Blacksmith (Recommended) | Depot (GHA Runners) |
| --- | --- | --- | --- |
| **Monthly Base Fee** | $0 (Free plan) / $4/user (Team for larger runners) | **$0 (pay-as-you-go)** | **$20/mo** (Developer, 2k mins) / $200/mo (Startup) |
| **Free Monthly Credit** | $12/mo (Free) / $18/mo (Pro/Team) | **$12/mo (3,000 2-vCPU Linux mins)** | Included in $20/$200 plan |
| **Linux x64 — 2 vCPU** | $0.006/min | **$0.004/min** (-33%) | $0.006/min |
| **Linux x64 — 4 vCPU** | $0.012/min (Team+ only) | **$0.008/min** (-33%) | $0.012/min |
| **Linux x64 — 8 vCPU** | $0.022/min (Team+ only) | **$0.016/min** (-27%) | $0.024/min (+9%) |
| **macOS Apple Silicon** | $0.062/min (3-core M1) | **$0.080/min (6-core M4, 24 GB)** | $0.080/min (7–8 core M4; non-elastic peak queues) |
| **Windows x64** | $0.010/min (2-core) | $0.008/min (2-core, Public Beta) | $0.008/min (2-core) |
| **Actions Cache** | Standard GitHub Cache (10 GB/repo) | **4x faster colocated cache (25 GB/repo included)** | **10x faster distributed cache (25 GB included)** |
| **Concurrency Caps** | 20 (Free) / 40 (Pro) | **Unlimited** | Plan dependent |
| **Org Requirement** | Works on personal repos | **Requires GitHub Org** (free) | **GHA runners require Org** (Depot CI works on personal) |
| **Best Fit** | Low-volume or public repos | **Rust / Cargo / Tauri / macOS CI** | Docker-heavy builds & BYO-AWS compliance |

## Why Blacksmith Beats Depot for Mercury

1. **No Docker Workload:** Depot's standout advantage is remote BuildKit Docker image caching. Mercury is pure Rust (`workspace-core`, `crew-core`, `local-brain-server`, `src-tauri`) + Vite/Vitest with zero Docker builds.
2. **Cheaper at 4–8 vCPU Rust Sweet Spot:** Compiling Rust (`rusqlite`, `ring`, `whisper-rs`, `tauri`) scales strongly up to 8 vCPUs. Blacksmith's `blacksmith-8vcpu-ubuntu-2404` costs **$0.016/min** vs. Depot's **$0.024/min** (33% cheaper per minute, with no $20/mo base fee) and finishes ~2x faster than GitHub's standard Linux runner.
3. **Faster macOS M4 Without Paying 10x M1 Tax:** GitHub's standard `macos-latest` (3-core M1, $0.062/min) already exhausted Mercury's private account budget. Blacksmith's 6-core M4 (`blacksmith-6vcpu-macos-latest`, $0.08/min) finishes Rust + Tauri builds ~2–2.5x faster, lowering per-release macOS cost by ~35% while cutting release latency well under 10 minutes.

## Cutover Checklist (Before Merging This PR)

1. Transfer `mysticalsin/mercury` into a free GitHub Organization (e.g., `rain-labs/mercury`).
2. Install the [Blacksmith GitHub App](https://app.blacksmith.sh) on that organization and grant access to `mercury`.
3. Merge this PR (Windows Tauri release stays on `windows-latest` while Blacksmith Windows remains in Public Beta).
