import type { ClientRequest, EngineResponse, EngineStreamEvent } from './protocol';

const hasTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const REQUEST_TIMEOUT_MS = 2500;

function withTimeout<T>(promise: Promise<T>, message: string, ms = REQUEST_TIMEOUT_MS): Promise<T> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(message)), ms);
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (error) => {
        clearTimeout(timer);
        reject(error);
      },
    );
  });
}

/** True only inside the Tauri shell, where the native pipe client exists. */
export function isTauriShell(): boolean {
  return hasTauri;
}

/** One round trip to the engine; false when the pipe is absent or silent. */
export async function probeEngine(): Promise<boolean> {
  if (!hasTauri) return false;
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    const response = await invoke<EngineResponse>('engine_request', {
      request: { op: 'GetSnapshot' },
    });
    return response.ok;
  } catch {
    return false;
  }
}

/**
 * Forwards one request through the Tauri host. Outside the desktop shell there
 * is no transport at all: callers must surface that as an offline state rather
 * than falling back to fabricated values.
 */
export async function sendRequest(
  request: ClientRequest,
  timeoutMs = REQUEST_TIMEOUT_MS,
): Promise<EngineResponse> {
  if (!hasTauri) {
    throw new Error('当前页面未运行在 Tauri 桌面壳内，无法连接 vc-engine');
  }
  const { invoke } = await import('@tauri-apps/api/core');
  return withTimeout(
    invoke<EngineResponse>('engine_request', { request }),
    'vc-engine 请求超时：命名管道没有响应',
    timeoutMs,
  );
}

/** Asks the Tauri host to spawn `vc-engine daemon` if it is not running. */
export async function startEngineProcess(): Promise<string> {
  if (!hasTauri) throw new Error('当前页面未运行在 Tauri 桌面壳内');
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string>('start_engine');
}

/**
 * Polls the engine for telemetry on a single in-flight request. Windows
 * named pipes cannot safely keep a blocking reader pending while the same
 * endpoint writes (the write blocks behind the read), so telemetry is pulled
 * with the normal request/response path instead of pushed from the daemon.
 */
export async function subscribeEvents(
  handler: (event: EngineStreamEvent) => void,
): Promise<() => void> {
  if (!hasTauri) return () => undefined;
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let faulted = false;
  let failures = 0;
  let everConnected = false;
  let lost = false;

  const tick = async (): Promise<void> => {
    if (stopped) return;
    try {
      const response = await sendRequest({ op: 'GetTelemetry' }, 700);
      if (response.ok) {
        failures = 0;
        everConnected = true;
        if (lost) {
          lost = false;
          handler({ type: 'TransportRestored' });
        }
        if (response.telemetry !== undefined) {
          if (response.telemetry.type === 'EngineFault') {
            if (!faulted) {
              faulted = true;
              handler(response.telemetry);
            }
          } else {
            faulted = false;
            handler(response.telemetry);
          }
        }
        if (response.snapshot.run_state === 'Faulted') {
          if (!faulted) {
            faulted = true;
            handler({
              type: 'EngineFault',
              code: 'ENGINE_FAULTED',
              message: '引擎报告音频链处于故障状态',
            });
          }
        } else {
          faulted = false;
        }
      }
    } catch {
      failures += 1;
      if (everConnected && failures >= 1 && !lost) {
        lost = true;
        handler({ type: 'TransportLost', message: 'vc-engine 命名管道已断开，正在重连' });
      }
    }
    if (!stopped) timer = setTimeout(() => void tick(), 33);
  };

  void tick();
  return () => {
    stopped = true;
    if (timer !== undefined) clearTimeout(timer);
  };
}

/** Opens the native file picker through the Tauri dialog plugin. */
export async function pickReferenceAudio(): Promise<string | null> {
  if (!hasTauri) return null;
  const { open } = await import('@tauri-apps/plugin-dialog');
  const picked = await open({
    multiple: false,
    directory: false,
    filters: [{ name: '参考音频', extensions: ['wav', 'mp3', 'flac', 'm4a', 'ogg'] }],
  });
  return typeof picked === 'string' ? picked : null;
}
