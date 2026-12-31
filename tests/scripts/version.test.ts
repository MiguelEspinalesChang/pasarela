import { test } from "node:test";
import assert from "node:assert/strict";
import {
  nextVersion,
  setBundleVersion,
  setCargoLockVersion,
  setCargoTomlVersion,
  setPackageJsonVersion,
} from "../../scripts/version.ts";

test("prerelease (the default) bumps the beta number", () => {
  assert.equal(nextVersion("1.0.0-beta.2", "prerelease"), "1.0.0-beta.3");
  assert.equal(nextVersion("1.0.0", "prerelease"), "1.0.1-beta.1");
});

test("patch, minor and major follow semver", () => {
  assert.equal(nextVersion("1.0.0-beta.2", "patch"), "1.0.0");
  assert.equal(nextVersion("1.0.0", "patch"), "1.0.1");
  assert.equal(nextVersion("1.0.0-beta.2", "minor"), "1.1.0");
  assert.equal(nextVersion("1.2.3", "major"), "2.0.0");
});

test("an explicit version must be valid and newer", () => {
  assert.equal(nextVersion("1.0.0-beta.2", "1.1.0-beta.1"), "1.1.0-beta.1");
  assert.equal(nextVersion("1.0.0-beta.2", "1.0.0"), "1.0.0");
  assert.throws(() => nextVersion("1.0.0-beta.2", "1.0.0-beta.2"), /must be newer/);
  assert.throws(() => nextVersion("1.0.0-beta.2", "0.9.0"), /must be newer/);
  assert.throws(() => nextVersion("1.0.0-beta.2", "next"), /Unknown version/);
});

test("package.json keeps its formatting", () => {
  const before = '{\n  "name": "pasarela",\n  "version": "1.0.0-beta.2",\n  "private": true\n}\n';
  assert.equal(
    setPackageJsonVersion(before, "1.0.0-beta.3"),
    '{\n  "name": "pasarela",\n  "version": "1.0.0-beta.3",\n  "private": true\n}\n',
  );
});

test("the build number goes up by one", () => {
  const conf = '    "macOS": {\n      "bundleVersion": "2",\n      "signingIdentity": "-"\n';
  assert.deepEqual(setBundleVersion(conf), {
    text: '    "macOS": {\n      "bundleVersion": "3",\n      "signingIdentity": "-"\n',
    build: 3,
  });
  assert.throws(() => setBundleVersion('"bundleVersion": "2b"'), /bundleVersion/);
  assert.throws(() => setBundleVersion("{}"), /bundleVersion/);
});

test("Cargo.toml changes only the package version", () => {
  const toml = '[package]\nname = "pasarela"\nversion = "1.0.0-beta.2"\n\n[dependencies]\nserde = { version = "1" }\n';
  assert.equal(
    setCargoTomlVersion(toml, "1.0.0-beta.3"),
    '[package]\nname = "pasarela"\nversion = "1.0.0-beta.3"\n\n[dependencies]\nserde = { version = "1" }\n',
  );
});

test("Cargo.lock changes only the pasarela entry", () => {
  const lock =
    '[[package]]\nname = "parking"\nversion = "2.0.0"\n\n[[package]]\nname = "pasarela"\nversion = "1.0.0-beta.2"\n';
  assert.equal(
    setCargoLockVersion(lock, "1.0.0-beta.3"),
    '[[package]]\nname = "parking"\nversion = "2.0.0"\n\n[[package]]\nname = "pasarela"\nversion = "1.0.0-beta.3"\n',
  );
  assert.throws(() => setCargoLockVersion("", "1.0.0"), /Cargo.lock/);
});
