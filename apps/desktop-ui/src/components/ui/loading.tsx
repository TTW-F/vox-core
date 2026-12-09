import { Button } from './button';

export interface ConnectingStateProps {
  message?: string;
  code?: string;
  shell: boolean;
  starting?: boolean;
  onStart?: () => void;
  onRetry: () => void;
}

/**
 * Shown until the first real engine snapshot arrives. When the daemon is not
 * running this is the only correct state — no numbers are invented to fill it.
 */
export function ConnectingState({ message, code, shell, starting, onStart, onRetry }: ConnectingStateProps) {
  const offline = message !== undefined;

  return (
    <div className="flex flex-col items-center gap-3 rounded-card border border-dashed border-line px-6 py-14 text-center">
      <p className="text-[14px] font-medium text-ink">{offline ? 'vc-engine 未连接' : '正在连接 vc-engine…'}</p>
      {offline && (
        <p className="max-w-[520px] text-[12px] leading-5 text-ink-2">
          {shell
            ? '桌面壳已启动，但本地命名管道没有响应。先启动引擎守护进程，再点「重试」。'
            : '当前是浏览器预览，无法访问 Windows 命名管道。请在 Tauri 桌面壳内打开，并先启动引擎守护进程。'}
        </p>
      )}
      {offline && <p className="max-w-[560px] text-[11px] leading-4 text-ink-3">{message}</p>}
      {code !== undefined && <span className="text-[10px] text-ink-3">错误码：{code}</span>}
      {offline && shell && (
        <div className="mt-1 flex items-center gap-2 rounded-ctl border border-line bg-raised px-3 py-2 font-mono text-[11px] text-ink-2">
          <span className="text-ink-3">D:\AAA-BianShen&gt;</span>
          cargo run -p vc-engine -- daemon
        </div>
      )}
      <div className="mt-1 flex items-center gap-2">
        {shell && onStart !== undefined && (
          <Button variant="primary" disabled={starting === true} onClick={onStart}>
            {starting === true ? '正在启动…' : '启动引擎'}
          </Button>
        )}
        <Button variant="secondary" disabled={starting === true} onClick={onRetry}>
          重试
        </Button>
      </div>
    </div>
  );
}
