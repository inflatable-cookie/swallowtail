- Freeze a session resume binding's attachment fingerprint when it is issued,
  imported or restored, so export refuses a plan for another configured-instance
  revision. `SessionResumeBinding::new` and `resource_free` now take the issuing
  plan, `without_model` is removed, and `accepted_by` reissues a binding under an
  accepting plan. Persisted records are unchanged. Export an imported binding
  after load or resume, or after `accepted_by`.
- Wake every future waiting on a `OneShotSignal`.
- Give idioms the host clock in whole seconds and enforce the option's maximum.
  `with_idiom_source` and `IdiomSessionOption::new` now take an
  `IdiomSourceRef`, which the prepared plan binds with the maximum through the
  new `IdiomSource` and `IdiomMaximum` capability constraints.
- Reject two versions on one interface axis at preflight, and keep the changed
  dimension on `StalePreflightPlan`.
