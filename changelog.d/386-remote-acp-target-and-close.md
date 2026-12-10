- Remote ACP connect now requires the endpoint reference to be the plan's
  instance target (`EndpointRef::from_instance_target`) and rejects any other.
- Remote ACP close reports failed cleanup when the HTTP `DELETE` or WebSocket
  close frame fails, and still sends it when events were left unread.
