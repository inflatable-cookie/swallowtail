# OpenCode HTTP 2.4.6 selected-path evidence

[Research 508](../../../../../docs/research/508-opencode-http-2-4-6-qualification.md)
describes the selected behavior and retry evidence.

- [Identity](identity.json) binds the official release asset, npm archives,
  common Darwin arm64 executable and served OpenAPI digest.
- [Shipped tree](shipped-tree.tsv) records every member of those archives
  using the [2.4.5 inventory format](../opencode-http-2.4.5/README.md).
- [Artifact delta](artifact-delta.json) compares member records against the
  frozen 2.4.5 tree. Its OpenAPI section compares decoded path and schema
  maps. For the selected comparison, retain the listed path/method pairs and
  recursively follow every local component schema reference. Added, removed
  and changed names are sorted. The selected prompt and generate request
  key sets come from the shipped schemas.

Run the digest-checked loopback proof with the extracted executable.

```sh
SWALLOWTAIL_OPENCODE_V2_EXECUTABLE=/path/to/extracted/opencode \
  effigy validate:opencode-http-v2-shipped
```
