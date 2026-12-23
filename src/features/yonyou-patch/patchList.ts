/**
 * Persistent patch list (`~/.fbip_patch_list.txt`): files collected from the project view
 * for a later export. Stored by the backend so it is shared across sessions (and with the
 * IntelliJ plugin, which uses the same file).
 */
import { call, commands, type PatchListAddResult } from "@/platform/ipc";
import { ipcPath } from "@/platform/paths";

export async function loadPatchList(): Promise<string[]> {
  return call(commands.patchListLoad());
}

/** Adds paths (folders are expanded by the backend); returns added / total counts. */
export async function addToPatchList(paths: readonly string[]): Promise<PatchListAddResult> {
  return call(commands.patchListAdd(paths.map(ipcPath)));
}

/** Empties the list; returns how many existing entries it held before. */
export async function clearPatchList(): Promise<number> {
  return call(commands.patchListClear());
}
