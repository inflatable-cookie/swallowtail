Bind working-resource I/O leases to the issuing host and enforce byte limits
while reading. Give JSON lifecycle stores one writer per document and keep the
open handle in step with a committed rename when directory sync fails.
