import type { ClientRequest, EngineResponse, EngineSnapshot, HotkeyAction } from '@/ipc/protocol';
import { sendRequest, startEngineProcess, subscribeEvents } from '@/ipc/client';
import { telemetryBus } from '@/telemetry/bus';
import { engineStore, type ConnectionState } from './engine-store';
import { buildBindings } from './hotkeys';
import { pushToast } from './toast-store';

let bootstrapped = false;
let unsubscribe: (() => void) | null = null;

function connectionFor(runState: EngineSnapshot['run_state']): ConnectionState {
  if (runState === 'Running') return 'connected';
  if (runState === 'Faulted') return 'fault';
  return 'degraded';
}

function applyResponse(response: EngineResponse): boolean {
  if (!response.ok) return false;
  const snapshot: EngineSnapshot = {
    ...response.snapshot,
    capabilities:
      response.snapshot.capabilities ?? {
        dsp_passthrough: true,
        monitor: true,
        hotkeys: false,
        voice_import: false,
        ai_voice: false,
      },
  };
  engineStore.set((state) => ({
    ...state,
    snapshot,
    fault:
      snapshot.run_state === 'Faulted'
        ? state.fault ?? { code: 'ENGINE_FAULTED', message: '引擎报告音频链处于故障状态' }
        : null,
    connection: connectionFor(snapshot.run_state),
  }));
  return true;
}

function reportFailure(error: unknown, notify = true): void {
  const message = error instanceof Error ? error.message : String(error);
  engineStore.set((state) => ({
    ...state,
    connection: 'fault',
    fault: { code: 'IPC_UNAVAILABLE', message },
  }));
  if (notify) pushToast({ tone: 'danger', title: '无法连接 vc-engine', description: message });
}

export async function refreshSnapshot(notifyFailure = true): Promise<boolean> {
  try {
    const response = await sendRequest({ op: 'GetSnapshot' });
    if (!response.ok) {
      pushToast({ tone: 'danger', title: '引擎拒绝快照请求', description: response.message });
      return false;
    }
    applyResponse(response);
    return true;
  } catch (error) {
    reportFailure(error, notifyFailure);
    return false;
  }
}

/**
 * Spawns the daemon through the Tauri host, then polls for the pipe. Only used
 * from the explicit offline button; nothing starts in the background silently.
 */
export async function startEngine(): Promise<boolean> {
  try {
    const path = await startEngineProcess();
    pushToast({ tone: 'info', title: '正在启动 vc-engine', description: path });
  } catch (error) {
    reportFailure(error);
    return false;
  }

  for (let attempt = 0; attempt < 16; attempt += 1) {
    await new Promise((resolve) => setTimeout(resolve, 500));
    if (await refreshSnapshot(false)) return true;
  }
  pushToast({
    tone: 'danger',
    title: 'vc-engine 没有响应',
    description: '进程已启动但命名管道仍未就绪，请查看引擎控制台输出。',
  });
  return false;
}

/**
 * Opens the event stream once, then pulls the first snapshot. There is no
 * simulator and no dev fallback: if the daemon is absent the shell stays in an
 * explicit offline state until the user starts `vc-engine daemon`.
 */
export async function bootstrapEngine(): Promise<void> {
  if (bootstrapped) return;
  bootstrapped = true;

  try {
    unsubscribe = await subscribeEvents((event) => {
      if (event.type === 'TelemetryTick') {
        telemetryBus.publish(event);
        return;
      }
      if (event.type === 'TransportLost') {
        engineStore.set((state) => ({
          ...state,
          snapshot: null,
          connection: 'connecting',
          fault: { code: 'IPC_LOST', message: event.message },
        }));
        pushToast({ tone: 'danger', title: '与 vc-engine 的连接已断开', description: event.message });
        return;
      }
      if (event.type === 'TransportRestored') {
        void refreshSnapshot(false);
        return;
      }
      if (event.type === 'EngineFault') {
        engineStore.set((state) => ({
          ...state,
          connection: 'fault',
          fault: { code: event.code, message: event.message },
        }));
        pushToast({ tone: 'danger', title: '引擎故障', description: event.message });
        return;
      }
      void refreshSnapshot();
    });
  } catch (error) {
    reportFailure(error);
    return;
  }

  const ok = await refreshSnapshot();
  if (!ok && engineStore.get().fault !== null) {
    pushToast({
      tone: 'warn',
      title: 'vc-engine 尚未连接',
      description: '请在项目根目录运行 cargo run -p vc-engine -- daemon，然后点「重试」。',
    });
  }
}

/** Detaches the Tauri listener; used by tests and hot reload. */
export function disposeEngineEvents(): void {
  unsubscribe?.();
  unsubscribe = null;
  bootstrapped = false;
}

/**
 * Sends one command. `optimistic` lets a control paint its new value before the
 * round trip completes; the previous snapshot is restored if the engine refuses.
 */
export async function runCommand(
  request: ClientRequest,
  optimistic?: (snapshot: EngineSnapshot) => EngineSnapshot,
): Promise<boolean> {
  const previous = engineStore.get().snapshot;
  if (previous !== null && optimistic !== undefined) {
    engineStore.set((state) => ({ ...state, snapshot: optimistic(previous) }));
  }
  try {
    const response = await sendRequest(request);
    if (!response.ok) {
      engineStore.set((state) => ({ ...state, snapshot: previous }));
      pushToast({ tone: 'danger', title: '指令未生效', description: response.message });
      return false;
    }
    applyResponse(response);
    return true;
  } catch (error) {
    engineStore.set((state) => ({ ...state, snapshot: previous }));
    reportFailure(error);
    return false;
  }
}

/** Master bypass, shared by the title bar and the voice deck. */
export async function setBypass(enabled: boolean): Promise<boolean> {
  const ok = await runCommand({ op: 'SetBypass', enabled }, (state) => ({ ...state, bypass: enabled }));
  if (ok) pushToast({ tone: 'info', title: enabled ? '已切回原声' : '声音处理已开启' });
  return ok;
}

/** Rebinding one of the three global slots, keeping per-voice bindings intact. */
export async function setGlobalHotkey(action: HotkeyAction, accelerator: string): Promise<boolean> {
  const snapshot = engineStore.get().snapshot;
  if (snapshot === null) return false;
  if (!snapshot.capabilities.hotkeys) {
    pushToast({
      tone: 'warn',
      title: '全局热键尚未接入引擎',
      description: '当前 vc-engine 尚未接入全局热键，改动不会被保存。',
    });
    return false;
  }
  const bindings = buildBindings(snapshot.voices, snapshot.hotkeys).map((binding) =>
    binding.action === action && binding.voice_id === null ? { ...binding, accelerator } : binding,
  );
  const ok = await runCommand({ op: 'SetHotkeys', bindings }, (state) => ({ ...state, hotkeys: bindings }));
  if (ok) {
    pushToast({ tone: 'ok', title: accelerator === '' ? '已清除热键' : `已绑定 ${accelerator}` });
  }
  return ok;
}

/** Rebinding a voice card's hotkey without touching the global slots. */
export async function setVoiceHotkey(voiceId: string, accelerator: string): Promise<boolean> {
  const snapshot = engineStore.get().snapshot;
  if (snapshot === null) return false;
  if (!snapshot.capabilities.hotkeys) {
    pushToast({
      tone: 'warn',
      title: '全局热键尚未接入引擎',
      description: '当前 vc-engine 尚未接入全局热键，改动不会被保存。',
    });
    return false;
  }
  const nextVoices = snapshot.voices.map((voice) =>
    voice.voice_id === voiceId ? { ...voice, hotkey: accelerator === '' ? null : accelerator } : voice,
  );
  const bindings = buildBindings(nextVoices, snapshot.hotkeys);
  const ok = await runCommand({ op: 'SetHotkeys', bindings }, (state) => ({
    ...state,
    voices: nextVoices,
    hotkeys: bindings,
  }));
  if (ok) {
    pushToast({ tone: 'ok', title: accelerator === '' ? '已清除热键' : `已绑定 ${accelerator}` });
  }
  return ok;
}

/** Pitch trim is a per-voice property; sliders stay silent on success. */
export async function updatePitchTrim(voiceId: string, semitones: number): Promise<boolean> {
  const snapshot = engineStore.get().snapshot;
  if (snapshot === null || !snapshot.capabilities.ai_voice) return false;
  return runCommand({ op: 'UpdateVoiceTuning', voice_id: voiceId, pitch_shift_semitones: semitones }, (state) => ({
    ...state,
    voices: state.voices.map((voice) =>
      voice.voice_id === voiceId ? { ...voice, default_pitch_shift_semitones: semitones } : voice,
    ),
  }));
}
