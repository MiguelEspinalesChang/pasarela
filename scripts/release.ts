/**
 * Bumps the app version and builds the release bundles: `pnpm release [bump] [flags]`.
 *
 *   bump        prerelease (default), patch, minor, major, or an explicit X.Y.Z / X.Y.Z-beta.N
 *   --dry-run   print what would change and stop
 *   --no-build  bump the version files only
 *
 * The macOS build number always goes up by one, so the new app replaces the installed one.
 * Nothing is committed: review the change and commit it yourself.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  nextVersion,
  setBundleVersion,
  setCargoLockVersion,
  setCargoTomlVersion,
  setPackageJsonVersion,
} from "./version.ts";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const FILES = {
  pkg: join(root, "package.json"),
  conf: join(root, "src-tauri/tauri.conf.json"),
  toml: join(root, "src-tauri/Cargo.toml"),
  lock: join(root, "src-tauri/Cargo.lock"),
};

function main(args: string[]): number {
  const flags = new Set(args.filter((arg) => arg.startsWith("--")));
  const unknown = [...flags].filter((flag) => flag !== "--dry-run" && flag !== "--no-build");
  const positional = args.filter((arg) => !arg.startsWith("--"));
  if (unknown.length || positional.length > 1) {
    console.error("Usage: pnpm release [prerelease|patch|minor|major|X.Y.Z[-beta.N]] [--dry-run] [--no-build]");
    return 2;
  }

  const text = {
    pkg: readFileSync(FILES.pkg, "utf8"),
    conf: readFileSync(FILES.conf, "utf8"),
    toml: readFileSync(FILES.toml, "utf8"),
    lock: readFileSync(FILES.lock, "utf8"),
  };
  const current = JSON.parse(text.pkg).version as string;
  const oldBuild = /"bundleVersion": "([^"]*)"/.exec(text.conf)?.[1];

  let version: string;
  let updated: typeof text;
  let build: number;
  try {
    version = nextVersion(current, positional[0] ?? "prerelease");
    const conf = setBundleVersion(text.conf);
    build = conf.build;
    // Compute every file before writing any, so a failure changes nothing.
    updated = {
      pkg: setPackageJsonVersion(text.pkg, version),
      conf: conf.text,
      toml: setCargoTomlVersion(text.toml, version),
      lock: setCargoLockVersion(text.lock, version),
    };
  } catch (error) {
    console.error(`release: ${(error as Error).message}`);
    return 1;
  }

  console.log(`Version: ${current} (build ${oldBuild}) -> ${version} (build ${build})`);
  if (flags.has("--dry-run")) {
    console.log("Dry run: nothing was written.");
    return 0;
  }
  for (const key of Object.keys(FILES) as (keyof typeof FILES)[]) {
    writeFileSync(FILES[key], updated[key]);
  }
  console.log("Updated package.json, src-tauri/tauri.conf.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock.");
  if (flags.has("--no-build")) return 0;

  const result = spawnSync("pnpm", ["tauri", "build"], { cwd: root, stdio: "inherit" });
  if (result.status !== 0) {
    console.error(
      `release: the build failed. The version is already ${version}; fix the problem and run \`pnpm tauri build\` (do not bump again).`,
    );
    return result.status ?? 1;
  }
  console.log(`\nBuilt Pasarela ${version} (build ${build}) in src-tauri/target/release/bundle/.`);
  console.log("Next: verify the signature, then review and commit the version change.");
  return 0;
}

process.exit(main(process.argv.slice(2)));
