# Foundation inventory

What the apps Mercury builds on do today. Made on 22 December 2026 by seven Sonnet agents, one source each. [PLAN.md](../PLAN.md) uses it, and [COVERAGE.md](COVERAGE.md) links it to the acceptance checks.

| File | IDs | Source | How it was examined |
|---|---|---|---|
| [agently-app.md](agently-app.md) | AG001 to AG480 | Agently for Mac 0.1.65, supplied by Tony | Bundle and release notes read. Never run |
| [recordings.md](recordings.md) | RC001 to RC110 | 15 screen recordings of Agently from Tony's Drive | Frames measured |
| [clone-status.md](clone-status.md) | CP001 to CP284 | `mysticalsin/agently-copy`, `work`, `b8e519f` | Run and clicked through, then compared with Agently's release notes |
| [mercury.md](mercury.md) | MC001 to MC247 | Mercury `cadbeb3` and the 0.2.0 Field Guide | Run on Linux, code read |
| [hover.md](hover.md) | HV001 to HV108 | `promptadvisers/hover`, `b25bccc`, MIT | Code read, core built and tested inside this workspace |
| [metis.md](metis.md) | MT rows | `mysticalsin/AskToto-Mantu`, `044b962`, MIT | Code read, voice and answering parts only |
| [superwhisper.md](superwhisper.md) | SW001 to SW197 | superwhisper 3.9.1, supplied by Tony | Interface text and logs read. Never run |

## Reading a row

- **Observed** means someone saw the code, text or pixels. It does not mean the feature was run.
- **Documented** means the maker says so.
- **Inferred** means there is a reason to believe it, which the row gives.
- `<scratch>` in a path is the temporary folder of the session that made these files. It no longer exists.

## Limits

- Nothing here was seen running on a Mac.
- Agently's main screens are loaded from its server, so they are known only from recordings, release notes and the clone.
- Rows were checked by sample, not one by one. If a row and the real app disagree, the app is right.

## Rights

Agently and superwhisper belong to their makers. These files describe behaviour in our own words, for a clean-room build. Do not add their code, prompts, artwork, sounds or long text here or to Mercury.
