import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, rmSync, statSync, chmodSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const source = JSON.parse(execFileSync("go", ["mod", "download", "-json", "github.com/fikrilal/agy-auth@v0.5.3"]));
if (source.Sum !== "h1:z+DAeQz4gUdW4HNw504tNgrGqm/mNVZ6CzVnWSPfyY8=") {
  throw new Error("Unexpected agy-auth source checksum");
}

const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (.+)$/m)[1].trim();
const output = resolve("src-tauri/binaries");
mkdirSync(output, { recursive: true });
const cwd = mkdtempSync(join(tmpdir(), "rota-agy-"));
try {
  // The module cache is read-only. Make a writable copy for patching.
  for (const path of readdirSync(source.Dir, { recursive: true })) {
    const from = join(source.Dir, path);
    const to = join(cwd, path);
    if (statSync(from).isDirectory()) mkdirSync(to, { recursive: true });
    else {
      copyFileSync(from, to);
      chmodSync(to, 0o644);
    }
  }
  execFileSync("git", ["apply", resolve("scripts/agy-auth/unified.patch")], { cwd });
  const build = (arch, target) => {
    const file = join(output, "rota-agy-auth-" + target + (process.platform === "win32" ? ".exe" : ""));
    execFileSync("go", ["build", "-mod=readonly", "-trimpath", "-ldflags=-s -w", "-o", file, "./cmd/agy-auth"], {
      cwd, env: { ...process.env, GOARCH: arch, CGO_ENABLED: "0" }, stdio: "inherit",
    });
    return file;
  };
  if (process.platform === "darwin") {
    // Tauri builds each slice before assembling the universal app.
    const arm = build("arm64", "aarch64-apple-darwin");
    const intel = build("amd64", "x86_64-apple-darwin");
    execFileSync("lipo", ["-create", arm, intel, "-output", join(output, "rota-agy-auth-universal-apple-darwin")]);
  } else {
    build(host.startsWith("aarch64") ? "arm64" : "amd64", host);
  }
} finally {
  rmSync(cwd, { recursive: true, force: true });
}
