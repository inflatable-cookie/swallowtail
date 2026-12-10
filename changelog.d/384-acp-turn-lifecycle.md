- Bind ACP cancellation to the active prompt, settle dropped turn starts before
  session reuse, and let failed session cancellation requests be retried.
  Reply to permission callbacks before sending `session/cancel`.
