import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";

const scope = "@earendil-works";
const sdkName = `${scope}/pi-coding-agent`;
const coreName = `${scope}/pi-agent-core`;
const aiName = `${scope}/pi-ai`;

async function writePackage(root, name, version, dependencies = {}) {
  const directory = join(root, "node_modules", name);
  await mkdir(directory, { recursive: true });
  await writeFile(join(directory, "package.json"), JSON.stringify({ name, version, dependencies }));
  return directory;
}

export async function provisionSdk(root, {
  version = "1.8.0",
  reportedVersion = version,
  coreVersion = version,
  nestedAiVersion,
} = {}) {
  const sdk = await writePackage(root, sdkName, version, {
    [coreName]: `^${version}`,
    [aiName]: `^${version}`,
  });
  const core = await writePackage(root, coreName, coreVersion, { [aiName]: `^${version}` });
  await writePackage(root, aiName, version);
  if (nestedAiVersion !== undefined) {
    await writePackage(core, aiName, nestedAiVersion);
  }
  const source = await readFile(new URL("fake-sdk.mjs", import.meta.url), "utf8");
  const entry = join(sdk, "index.mjs");
  await writeFile(entry, source.replace('VERSION = "1.8.0"', `VERSION = ${JSON.stringify(reportedVersion)}`));
  return entry;
}

if (import.meta.main) {
  console.log(await provisionSdk(process.argv[2]));
}
