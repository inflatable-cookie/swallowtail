- Keep cold workspace and affected-package builds out of small `TMPDIR`
  volumes. Their run-owned targets and extracted workspaces now default beside
  the sibling checkouts; `SWALLOWTAIL_VALIDATION_SCRATCH_ROOT` can override
  that location.
