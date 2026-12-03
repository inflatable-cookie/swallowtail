- Added opt-in Pi SDK sidecar wire v2. It accepts 1 MiB PNG prompts within
  a 2 MiB UTF-8 command record and reports SDK prompt rejection before the
  caller deadline. Existing v1 plans and launch recipes keep wire v1.
