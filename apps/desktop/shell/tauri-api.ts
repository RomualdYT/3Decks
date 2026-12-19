import { createStateReader } from "../frontend/src/api/editorState";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { AgentState, DeckConfig, ExtensionCatalog, ObsConfig, Schema } from "../frontend/src/app/types";
import type { components, operations } from "../frontend/src/api/generated";

export type ExtensionRequest = operations["manage_extension"]["requestBody"]["content"]["application/json"];


// Serialize reads so overlapping onboarding, save and refresh requests cannot
// apply a patch to a different baseline.
const stateReader = createStateReader((since) => invoke("get_editor_state", { since }));

export const agentApi = {
  artwork: async (signal: AbortSignal): Promise<Blob | null> => {
    if (signal.aborted) return null;
    const bytes = await invoke<ArrayBuffer>("get_artwork");
    return !signal.aborted && bytes.byteLength ? new Blob([bytes], { type: "image/png" }) : null;
  },
  extensions: () => invoke<ExtensionCatalog>("get_extensions"),
  manageExtension: (request: ExtensionRequest) => invoke<components["schemas"]["OperationResult"]>("manage_extension", { request }),
  schema: () => invoke<Schema>("get_catalog"),
  config: async (): Promise<components["schemas"]["ConfigRead"]> => ({ config: await invoke<DeckConfig>("get_config"), path: "Configuration Tauri" }),
  save: async (config: DeckConfig): Promise<components["schemas"]["ConfigSaved"]> => ({ saved: true, config: await invoke<DeckConfig>("save_config", { document: config }) }),
  state: () => stateReader(),
  apps: () => invoke<components["schemas"]["Apps"]>("get_apps"),
  pickPath: async (kind: "file" | "folder"): Promise<components["schemas"]["PathSelection"]> => {
    const path = await open({ multiple: false, directory: kind === "folder" });
    return { cancelled: path === null, path: path ?? "", kind };
  },
  rotatePairing: () => invoke<AgentState["pairing"]>("rotate_pairing"),
  revokePairedDevice: (deviceId: string) => invoke<components["schemas"]["DeviceRevoked"]>("revoke_paired_device", { deviceId }),
  openPermissionSettings: (permission: string) => invoke<components["schemas"]["PermissionOpened"]>("open_permission_settings", { permission }),
  testObs: (config: ObsConfig) => invoke<components["schemas"]["ObsStatus"]>("test_obs", { config }),
};
