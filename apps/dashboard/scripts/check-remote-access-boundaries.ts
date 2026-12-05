import { readFileSync, readdirSync } from "node:fs";
import { dirname, relative, resolve, sep } from "node:path";
import { preprocess } from "svelte/compiler";
import ts from "typescript";

const src = resolve(import.meta.dirname, "../src");
const publicMode = resolve(src, "modes/public");
const remoteAccess = resolve(publicMode, "remote-access");
const wasm = resolve(src, "e2e-wasm");
const core = resolve(src, "../../shared/remote-access-core");
const coreSrc = resolve(core, "src");
const allowedCoreImports = new Set([
  "@pontia/remote-access-core/deviceHandle",
  "@pontia/remote-access-core/edgeEndpoint",
]);
// The only SPA module that may reference remote access; it loads the separately built module.
const loader = resolve(publicMode, "remoteAccessLoader.svelte.ts");
const imports: { file: string; specifier: string; target: string }[] = [];

function within(file: string, directory: string): boolean {
  return file === directory || file.startsWith(`${directory}${sep}`);
}

function sourceFiles(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const file = resolve(directory, entry.name);
    return entry.isDirectory() ? sourceFiles(file) : /\.(ts|js|svelte)$/.test(file) ? [file] : [];
  });
}

function collectImports(file: string, source: string): void {
  for (const { fileName: specifier } of ts.preProcessFile(source, true, true).importedFiles) {
    const path = specifier.split("?")[0].replace(/\.(ts|js)$/, "");
    const target = path.startsWith(".")
      ? resolve(dirname(file), path)
      : path.startsWith("$lib/")
        ? resolve(src, "lib", path.slice("$lib/".length))
        : path.startsWith("$dashboard-mode/")
          ? resolve(publicMode, path.slice("$dashboard-mode/".length))
          : path;
    imports.push({ file, specifier, target });
  }
}

for (const file of [...sourceFiles(src), ...sourceFiles(coreSrc)]) {
  const source = readFileSync(file, "utf8");
  if (file.endsWith(".svelte")) {
    await preprocess(source, {
      script: ({ content }) => {
        collectImports(file, content);
      },
    });
  } else {
    collectImports(file, source);
  }
}

const violations: string[] = [];
const manifest = JSON.parse(readFileSync(resolve(core, "package.json"), "utf8"));
for (const field of [
  "dependencies",
  "peerDependencies",
  "optionalDependencies",
  "devDependencies",
]) {
  if (Object.keys(manifest[field] ?? {}).length)
    violations.push("remote-access-core must have zero dependencies.");
}
for (const { file, specifier, target } of imports) {
  const report = (message: string) => {
    violations.push(`${relative(src, file)}: ${specifier}: ${message}`);
  };
  if (within(file, coreSrc) && !(specifier.startsWith(".") && within(target, coreSrc))) {
    report("remote-access-core must remain dependency-free.");
  }
  if (
    within(file, remoteAccess) &&
    !within(target, remoteAccess) &&
    !allowedCoreImports.has(specifier) &&
    !within(target, wasm)
  ) {
    report("Remote access may depend only on its own modules, remote-access-core and E2E wasm.");
  }
  if (!within(file, remoteAccess) && !within(file, wasm)) {
    if (within(target, wasm)) {
      report("The SPA must not load E2E wasm; it belongs to remote access.");
    } else if (within(target, remoteAccess) && file !== loader) {
      report("The SPA must load remote access through remoteAccessLoader.");
    } else if (
      within(target, remoteAccess) &&
      target !== remoteAccess &&
      target !== resolve(remoteAccess, "index")
    ) {
      report("remoteAccessLoader must use the remote-access entry point.");
    }
  }
}

if (violations.length > 0) {
  console.error(violations.join("\n"));
  process.exitCode = 1;
} else {
  console.log("Remote access dependency boundaries passed.");
}
