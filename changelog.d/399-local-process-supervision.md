- Wake local process waiters and output readers after releasing the state lock.
- Preserve cleanup evidence when local process supervision fails to start.
- Keep the first published wait result in scripted process fixtures through
  later stop requests and exit completions.
