- Let generic ACP use the full event buffer. On semantic overflow, deliver
  accepted events in order, then surface `swallowtail.event_buffer_rejected`
  and report `RuntimeFailed` while joining cleanup.
