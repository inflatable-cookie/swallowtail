- Require host access-profile evidence for sign-in completion. The runtime
  checks the bound account, endpoint audience, mechanism, and billing before
  storing credentials. Async completion now returns the session on failure,
  matching synchronous completion.
