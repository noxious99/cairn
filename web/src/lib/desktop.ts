// Calls into the desktop app (Tauri). Only meaningful when `inDesktopApp`.

type TauriGlobal = { core: { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> } };

export function invoke(cmd: string, args?: Record<string, unknown>): Promise<unknown> {
  const tauri = (window as unknown as { __TAURI__?: TauriGlobal }).__TAURI__;
  return tauri ? tauri.core.invoke(cmd, args) : Promise.resolve();
}
