- Use a single sign-in core with typed sessions and replace the runtime and
  Codex source includes with Rust modules.
- Share ACP initialize and version validation, and classify authentication
  failures by their ACP error code.
- Build configured instances from named required fields and mark extensible
  core enums `#[non_exhaustive]`. Semantic ranges and exclusions use
  SemVer precedence, and exact pins retain their build identity.
- Validate idiom text against field-specific limits and construct registry
  packages from validated records.
