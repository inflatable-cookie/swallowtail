- Move `cursor-agent.acp`, `grok-build.acp`, and `kimi-code.acp` onto
  `swallowtail-adapter-acp` descriptors (`CURSOR`, `GROK`, `KIMI`), preserving
  exact version claims, build-ID checks, delegated credential leases, and
  Grok's `cached_token` authentication handoff.
- Remove `swallowtail-adapter-cursor`, `swallowtail-adapter-grok`, and
  `swallowtail-adapter-kimi`, along with the cut `cursor-agent.catalogue`,
  `cursor-agent.headless`, `grok-build.catalogue`, `kimi-code.headless`, and
  `kimi-code.local-server` routes, obsolete Grok helper scripts, and Q-004.
