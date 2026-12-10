- Deliver valid chat, HTTP, and remote ACP SSE records before a terminal decode
  error, independent of chunking. Preserve remote ACP error classification and
  let HTTP callers configure the successful stream's per-event bound.
