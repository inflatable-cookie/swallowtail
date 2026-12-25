# Knowledge index

Current truth for Swallowtail. Every topic has exactly one owning file. Link
to it; don't restate it.

When sources disagree, contracts govern behaviour, then architecture, then
vision. Specs and research stay provisional until promoted.

| Topic | Owner |
| --- | --- |
| Vision and non-goals | [vision.md](vision.md) |
| System shape and dependency direction | [architecture/](architecture/README.md) |
| Durable rules and interfaces | [contracts/](contracts/README.md) |
| Current consumers and their routes | [architecture/consumer-runtime-evidence.md](architecture/consumer-runtime-evidence.md) |
| Route tiers and retained surface | [architecture/route-dispositions.md](architecture/route-dispositions.md) |
| Working rules | [contracts/001-working-rules.md](contracts/001-working-rules.md) |
| Repository authority and consumer boundaries | [contracts/002-repository-authority.md](contracts/002-repository-authority.md), [architecture/repository-authority-map.md](architecture/repository-authority-map.md) |
| How we release | [contracts/release.md](contracts/release.md) (rules: [Contract 036](contracts/036-crate-release-and-compatibility-boundary.md)) |
| Version currentness procedure | [operations/version-currentness-checkpoint.md](operations/version-currentness-checkpoint.md) (rules: [Contract 029](contracts/029-interface-version-qualification-and-compatibility.md)) |
| SDK original qualification and retired prototype provenance | [operations/claude-agent-sdk-trusted-qualification.md](operations/claude-agent-sdk-trusted-qualification.md), [operations/claude-agent-sdk-prototype-retirement.md](operations/claude-agent-sdk-prototype-retirement.md) |
| Codex native trusted project and command approval | [operations/codex-trusted-project.md](operations/codex-trusted-project.md) |
| Claude SDK trusted workspace target and offline proof | [operations/claude-agent-sdk-trusted-workspace.md](operations/claude-agent-sdk-trusted-workspace.md) |
| Claude SDK trusted boundary proof and enablement blockers | [operations/claude-agent-sdk-trusted-boundary.md](operations/claude-agent-sdk-trusted-boundary.md) |
| Rust lint set, lock-poison policy and lint suppression | [operations/rust-lint-policy.md](operations/rust-lint-policy.md) |
| Writing style | [contracts/writing-style.md](contracts/writing-style.md) |
| Specs, provisional or promoted | [specs/](specs/README.md) |
| Open questions | [questions.md](questions.md) |

Product documentation and evidence that live outside this folder:

| Material | Location |
| --- | --- |
| Consumer integration guides, route and feature matrices | [`docs/guides/`](../guides/README.md) |
| Release compatibility notes and consumer handoff records | [`docs/releases/`](../releases/README.md) |
| Retained research evidence, cited by contracts and the feature matrix | [`docs/research/`](../research/README.md) |
| Public API, route and dependency baselines | `release-baselines/` |
