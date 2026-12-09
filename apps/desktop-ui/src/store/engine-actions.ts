import type { ClientRequest, EngineResponse, EngineSnapshot, HotkeyAction } from '@/ipc/protocol';
import { sendRequest, startEngineProcess, subscribeEvents } from '@/ipc/client';
import { telemetryBus } from '@/telemetry/bus';
import { engineStore, type ConnectionState } from './engine-store';
import { buildBindings, HOTKEY_ACTION_LABELS } from './hotkeys';
import { pushToast } from './toast-store';

let bootstrapped = false;
let unsubscribe: (() => void) | null = null;

/**
 * Player-facing copy rules for floating feedback:
 * - never name the daemon, the pipe, a file path or a protocol verb;
 * - the title says what happened, the description only says what to do next.
 */
function retryAction(): { label: string; onClick: () => void } {
  return {
    label: '重试',
    onClick: () => {
      void refreshSnapshot();
    },
  };
}

/** Engine reasons are already plain Chinese; only cap the length a card can hold. */
function reasonOf(message: string): string | undefined {
  const text = message.trim();
  if (text === '') return undefined;
  // Anything with Latin identifiers ("embedding", "0x8007…") belongs in logs,
  // not on a card a player reads mid-match.
  if (/[A-Za-z]{2,}/.test(text)) return undefined;
  return text.length > 36 ? `${text.slice(0, 34)}…` : text;
}

/** Known failure codes get a sentence a player can act on. */
const FAILURE_COPY: Record<string, string> = {
  VOICE_NOT_LOADED: '音色没有加载成功，请重新选择音色。',
  VOICE_RENAME_FAILED: '重命名没有保存，请重试。',
  VOICE_DELETE_FAILED: '删除没有完成，请重试。',
  VOICE_IMPORT_FAILED: '音色提取失败，请换一段更干净的人声。',
  DEVICE_ENUM_FAILED: '读不到音频设备，请检查连接后重试。',
  HOTKEYS_NOT_IMPLEMENTED: '当前版本还没有接入热键。',
};

function failureReason(code: string, message: string): string {
  return FAILURE_COPY[code] ?? reasonOf(message) ?? '请重试；持续失败请重启应用。';
}

function notifyHotkeysUnavailable(): void {
  pushToast({
    tone: 'warn',
    title: '全局热键暂不可用',
    description: '当前版本还没有接入热键，改动不会保存。',
  });
}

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
  if (notify) {
    pushToast({
      tone: 'danger',
      title: '变声引擎没有响应',
      description: '点「重试」重新连接；若仍失败，重启应用即可。',
      action: retryAction(),
    });
  }
}

export async function refreshSnapshot(notifyFailure = true): Promise<boolean> {
  try {
    const response = await sendRequest({ op: 'GetSnapshot' });
    if (!response.ok) {
      if (notifyFailure) {
        pushToast({
          tone: 'danger',
          title: '读取运行状态失败',
          description: '请重试；持续失败请重启应用。',
          action: retryAction(),
        });
      }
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
    await startEngineProcess();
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
    title: '变声引擎启动超时',
    description: '请检查麦克风是否被其他程序占用，再重新启动。',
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
        pushToast({
          tone: 'warn',
          title: '变声引擎连接中断',
          description: '正在自动重连，变声会短暂中断。',
        });
        return;
      }
      if (event.type === 'TransportRestored') {
        void refreshSnapshot(false).then((ok) => {
          if (ok) pushToast({ tone: 'ok', title: '已重新连接' });
        });
        return;
      }
      if (event.type === 'EngineFault') {
        engineStore.set((state) => ({
          ...state,
          connection: 'fault',
          fault: { code: event.code, message: event.message },
        }));
        pushToast({
          tone: 'danger',
          title: '音频引擎故障',
          description: '变声已停止，请到「设备与性能」查看原因。',
        });
        return;
      }
      void refreshSnapshot();
    });
  } catch (error) {
    // Cold start without a daemon: the empty state already explains it, a toast
    // here would only repeat the same sentence on top of the page.
    reportFailure(error, false);
    return;
  }

  await refreshSnapshot(false);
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
      pushToast({
        tone: 'danger',
        title: '设置未保存',
        description: failureReason(response.code, response.message),
      });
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
  // The Dock switch and the latency capsule already show the new state; a toast
  // here would only add noise to the control the player uses most.
  return runCommand({ op: 'SetBypass', enabled }, (state) => ({ ...state, bypass: enabled }));
}

/** Rebinding one of the three global slots, keeping per-voice bindings intact. */
export async function setGlobalHotkey(action: HotkeyAction, accelerator: string): Promise<boolean> {
  const snapshot = engineStore.get().snapshot;
  if (snapshot === null) return false;
  if (!snapshot.capabilities.hotkeys) {
    notifyHotkeysUnavailable();
    return false;
  }
  const bindings = buildBindings(snapshot.voices, snapshot.hotkeys).map((binding) =>
    binding.action === action && binding.voice_id === null ? { ...binding, accelerator } : binding,
  );
  const ok = await runCommand({ op: 'SetHotkeys', bindings }, (state) => ({ ...state, hotkeys: bindings }));
  if (ok) {
    const label = HOTKEY_ACTION_LABELS[action];
    pushToast({
      tone: 'ok',
      title: accelerator === '' ? `已清除「${label}」的热键` : `已将「${label}」绑定到 ${accelerator}`,
    });
  }
  return ok;
}

/** Rebinding a voice card's hotkey without touching the global slots. */
export async function setVoiceHotkey(voiceId: string, accelerator: string): Promise<boolean> {
  const snapshot = engineStore.get().snapshot;
  if (snapshot === null) return false;
  if (!snapshot.capabilities.hotkeys) {
    notifyHotkeysUnavailable();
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
    const name = snapshot.voices.find((voice) => voice.voice_id === voiceId)?.display_name ?? '该音色';
    pushToast({
      tone: 'ok',
      title: accelerator === '' ? `已清除「${name}」的热键` : `已将「${name}」绑定到 ${accelerator}`,
    });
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
