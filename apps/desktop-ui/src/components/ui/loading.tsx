import { ChevronDown } from 'lucide-react';
import type { ReactNode } from 'react';
import { Button } from './button';

export interface ConnectingStateProps {
  message?: string;
  code?: string;
  shell: boolean;
  starting?: boolean;
  onStart?: () => void;
  onRetry: () => void;
}

function DiagRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex gap-3 text-[10px] leading-relaxed">
      <span className="w-16 shrink-0 text-ink-3">{label}</span>
      <span className="min-w-0 font-mono break-all text-ink-2">{children}</span>
    </div>
  );
}

/**
 * Shown until the first real engine snapshot arrives. When the daemon is not
 * running this is the only correct state — no numbers are invented to fill it.
 * Error codes and shell commands are developer material: they live behind a
 * closed-by-default disclosure instead of leading the page.
 */
export function ConnectingState({ message, code, shell, starting, onStart, onRetry }: ConnectingStateProps) {
  const offline = message !== undefined;

  return (
    <div className="flex flex-col items-center gap-3 rounded-card border border-dashed border-line px-6 py-12 text-center">
      <p className="text-[14px] font-medium text-ink">{offline ? '变声引擎未连接' : '正在连接变声引擎…'}</p>
      {offline && (
        <p className="max-w-[520px] text-[12px] leading-5 text-ink-2">
          {shell
            ? '桌面应用已启动，但本地音频服务没有响应。先启动变声引擎，再点「重试」。'
            : '当前是浏览器预览，无法连接本地引擎。请在桌面应用内打开，并先启动变声引擎。'}
        </p>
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
      {offline && (
        <details className="group mt-3 w-full max-w-[520px] border-t border-line pt-2 text-left">
          <summary className="flex w-fit cursor-pointer list-none items-center gap-1.5 rounded-ctl px-1 py-1 text-[10px] text-ink-3 outline-none transition-colors duration-100 hover:text-ink-2 focus-visible:ring-2 focus-visible:ring-accent/45 focus-visible:ring-offset-1">
            <ChevronDown
              className="h-3 w-3 transition-transform duration-100 group-open:rotate-180"
              strokeWidth={1.75}
            />
            高级诊断
          </summary>
          <div className="mt-2 space-y-1.5 rounded-ctl border border-line bg-raised/60 px-3 py-2.5 select-text">
            {code !== undefined && <DiagRow label="错误码">{code}</DiagRow>}
            {message !== undefined && <DiagRow label="最近错误">{message}</DiagRow>}
            {shell && <DiagRow label="手动启动">cargo run -p vc-engine -- daemon</DiagRow>}
          </div>
        </details>
      )}
    </div>
  );
}
