- Opened the `0.8` line: the workspace version is `0.8.0` ahead of release
  prepare, and the README still pins `v0.7.1`. A new minor line may drop a
  tagged route or package only when `release-baselines/removals-0.8.0.txt`
  lists it. The route, front-door and public-API gates require the list to
  match the actual drops exactly.
