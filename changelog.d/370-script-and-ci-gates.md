- Lint the maintained shell scripts and hooks with shellcheck, the Python
  scripts with Ruff, and the GitHub workflows with actionlint, all at versions
  pinned in `config/pins.env`, through `effigy lint:scripts` and in CI.
- Syntax-check every maintained shell script through one glob, and check that
  the scripts CI calls and the scripts Effigy selectors call match, with each
  difference listed and explained.
- Run `cargo deny check bans` beside the advisory, license and source checks:
  duplicate versions warn, and wildcard version requirements are denied.
- Retire the frozen v0.5.4 route-ledger checks and the unchanged-set shorthand
  from the release front-door check, so each release note lists its package and
  route inventories in full.
