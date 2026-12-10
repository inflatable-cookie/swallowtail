- Pin the OpenCode v2 same-batch form cancellation semantics with a
  deterministic test. A form created and cancelled in one event batch never
  reaches the consumer, and a late answer under the announced callback id
  fails cleanly without reaching the provider.
