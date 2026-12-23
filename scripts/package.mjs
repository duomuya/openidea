/**
 * `pnpm package:fast` — the release build without its link-time cost: 16 codegen
 * units instead of 1 and no thin LTO, through Cargo's `CARGO_PROFILE_RELEASE_*`
 * overrides (this process only, `Cargo.toml` untouched). Everything else is the
 * release build, so the installer runs like one. The first fast build compiles
 * the workspace once; later runs are incremental.
 *
 * `pnpm package:release` builds with the real release profile (codegen-units=1,
 * thin LTO) — the quality build for shipping.
 */
import { spawnSync } from "node:child_process";

process.env.CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16";
process.env.CARGO_PROFILE_RELEASE_LTO = "false";
process.env.CARGO_PROFILE_RELEASE_OPT_LEVEL = "2";

const result = spawnSync(process.execPath, ["scripts/tauri.ts", "build", ...process.argv.slice(2)], {
  stdio: "inherit",
});
process.exit(result.status ?? 1);
