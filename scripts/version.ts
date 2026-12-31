/**
 * Pure helpers for `pnpm release`: compute the next version and rewrite the files that hold it.
 *
 * Versions look like `1.0.0` or `1.0.0-beta.2`. `package.json` is the app version (Tauri reads
 * it through `"version": "../package.json"`); Cargo files are kept in step; the macOS build
 * number (`bundle.macOS.bundleVersion`, CFBundleVersion) goes up by one on every release.
 */

export type Bump = "prerelease" | "patch" | "minor" | "major";

interface Parsed {
  major: number;
  minor: number;
  patch: number;
  pre: { tag: string; n: number } | null;
}

const VERSION = /^(\d+)\.(\d+)\.(\d+)(?:-([a-z]+)\.(\d+))?$/;

function parse(version: string): Parsed {
  const m = VERSION.exec(version);
  if (!m) throw new Error(`Unknown version "${version}". Use X.Y.Z or X.Y.Z-beta.N.`);
  return {
    major: Number(m[1]),
    minor: Number(m[2]),
    patch: Number(m[3]),
    pre: m[4] ? { tag: m[4], n: Number(m[5]) } : null,
  };
}

function format(v: Parsed): string {
  const core = `${v.major}.${v.minor}.${v.patch}`;
  return v.pre ? `${core}-${v.pre.tag}.${v.pre.n}` : core;
}

/** Negative when a < b, following semver (a release is newer than its prereleases). */
function compare(a: Parsed, b: Parsed): number {
  const core = a.major - b.major || a.minor - b.minor || a.patch - b.patch;
  if (core !== 0) return core;
  if (!a.pre || !b.pre) return (a.pre ? -1 : 0) - (b.pre ? -1 : 0);
  if (a.pre.tag !== b.pre.tag) return a.pre.tag < b.pre.tag ? -1 : 1;
  return a.pre.n - b.pre.n;
}

/** Next version for a bump kind, or an explicit version that must be newer than `current`. */
export function nextVersion(current: string, bump: Bump | string): string {
  const v = parse(current);
  switch (bump) {
    case "prerelease":
      return v.pre
        ? format({ ...v, pre: { tag: v.pre.tag, n: v.pre.n + 1 } })
        : format({ ...v, patch: v.patch + 1, pre: { tag: "beta", n: 1 } });
    case "patch":
      return v.pre ? format({ ...v, pre: null }) : format({ ...v, patch: v.patch + 1 });
    case "minor":
      return format({ major: v.major, minor: v.minor + 1, patch: 0, pre: null });
    case "major":
      return format({ major: v.major + 1, minor: 0, patch: 0, pre: null });
    default: {
      const target = parse(bump);
      if (compare(target, v) <= 0) throw new Error(`${bump} must be newer than ${current}.`);
      return format(target);
    }
  }
}

function replaceOnce(text: string, pattern: RegExp, replacement: string, what: string): string {
  if (!pattern.test(text)) throw new Error(`Could not find the version in ${what}.`);
  return text.replace(pattern, replacement);
}

export function setPackageJsonVersion(text: string, version: string): string {
  return replaceOnce(text, /^(  "version": )"[^"]*"/m, `$1"${version}"`, "package.json");
}

/** Raises `bundleVersion` by one; it must be a whole number. */
export function setBundleVersion(text: string): { text: string; build: number } {
  const m = /"bundleVersion": "([^"]*)"/.exec(text);
  if (!m || !/^\d+$/.test(m[1])) {
    throw new Error('tauri.conf.json needs a numeric "bundleVersion" under bundle.macOS.');
  }
  const build = Number(m[1]) + 1;
  return { text: text.replace(m[0], `"bundleVersion": "${build}"`), build };
}

export function setCargoTomlVersion(text: string, version: string): string {
  return replaceOnce(
    text,
    /(\[package\][^[]*?\nversion = )"[^"]*"/,
    `$1"${version}"`,
    "src-tauri/Cargo.toml",
  );
}

export function setCargoLockVersion(text: string, version: string): string {
  return replaceOnce(
    text,
    /(\nname = "pasarela"\nversion = )"[^"]*"/,
    `$1"${version}"`,
    "src-tauri/Cargo.lock",
  );
}
