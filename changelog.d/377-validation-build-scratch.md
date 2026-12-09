- Keep cold workspace and affected-package builds out of small `TMPDIR`
  volumes. Their run-owned targets and extracted workspaces now default beside
  the sibling checkouts; the courier runner also sets its child `TMPDIR` to
  that root so the nested helper reuses the marked target.
  `SWALLOWTAIL_VALIDATION_SCRATCH_ROOT` can override the location.
